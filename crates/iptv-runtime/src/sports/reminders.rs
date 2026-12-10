//! Durable kickoff preferences and owner-bound foreground notification scheduling.
use super::SportsSnapshot;
use crate::inspection::{InspectionControl, InspectionError, InspectionResult};
use crate::{Error, Runtime, RuntimeEvent};
use iptv_core::sports::{
    Event, EventKey, Interval, WatchStatus,
    identity::EventLinks,
    reminders::{Alarm, Delivery, Reminder, ReminderKey},
};
use iptv_import::CancelToken;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::task::Poll;
use std::time::Duration;

const LOOKUP_RETRY_DELAY: Duration = Duration::from_millis(250);
const MAX_LOOKUP_RETRIES: usize = 2;

#[derive(Default)]
pub(crate) struct State(RefCell<Option<ActivePlan>>);

struct ActivePlan {
    cancel: CancelToken,
    window: Interval,
    events: Vec<(EventKey, Interval)>,
    redirects: Vec<(EventKey, EventKey)>,
}

impl State {
    pub(crate) fn retire(&self) {
        let old = self.0.borrow_mut().take();
        if let Some(old) = old {
            old.cancel.cancel();
        }
    }

    fn retire_failed(&self, failed: &CancelToken) {
        // Replacing or retiring an active plan always cancels its token.
        // Failure of an older preference read cannot retire its successor.
        if !failed.is_canceled() {
            self.retire();
        }
    }

    fn publish(
        &self,
        window: Interval,
        events: &[Event],
        links: &EventLinks,
    ) -> Option<CancelToken> {
        let mut schedule: Vec<_> = events
            .iter()
            .filter_map(|event| event.interval.map(|interval| (event.key.clone(), interval)))
            .collect();
        schedule.sort_unstable();
        let redirects: Vec<_> = links
            .redirects()
            .map(|(original, canonical)| (original.clone(), canonical.clone()))
            .collect();
        let mut active = self.0.borrow_mut();
        if active.as_ref().is_some_and(|plan| {
            plan.window == window && plan.events == schedule && plan.redirects == redirects
        }) {
            return None;
        }
        let cancel = CancelToken::new();
        let old = active.replace(ActivePlan {
            cancel: cancel.clone(),
            window,
            events: schedule,
            redirects,
        });
        drop(active);
        if let Some(old) = old {
            old.cancel.cancel();
        }
        Some(cancel)
    }
}

impl Runtime {
    /// Host delivery support for this owner. Durable settings survive a dormant host.
    pub fn sports_reminder_delivery(&self) -> Delivery {
        let services = self.services();
        if self.has_tasks()
            && services.is_current()
            && services.ports().sports_reminder_delivery != Delivery::Unavailable
        {
            // This scheduler belongs to the running owner. An OS alarm
            // adapter can provide its own background handoff in the future.
            Delivery::Foreground
        } else {
            Delivery::Unavailable
        }
    }

    /// Lists the profile's saved reminder preferences, including dormant ones.
    pub fn list_sports_reminders(
        &self,
    ) -> impl Future<Output = Result<Vec<Reminder>, Error>> + use<> {
        let stored = self.services().call(|store| store.sports_reminders());
        async move { Ok(stored.await?) }
    }

    /// Creates or edits one fixture preference. Reconcile the visible schedule after the write.
    pub fn upsert_sports_reminder(
        &self,
        event: EventKey,
        lead_seconds: u32,
        game: Interval,
        now: i64,
    ) -> impl Future<Output = Result<Reminder, Error>> + use<> {
        let services = self.services();
        let mut bytes = [0u8; 16];
        let key = (services.ports().entropy)(&mut bytes)
            .map(|()| ReminderKey(bytes.iter().map(|byte| format!("{byte:02x}")).collect()))
            .map_err(|_| Error::unavailable("could not assign Sports reminder identity"));
        self.sports_state().reminders.retire();
        let pending = key.map(|key| {
            services.call(move |store| {
                store.upsert_sports_reminder(&key, &event, lead_seconds, game, now)
            })
        });
        async move { Ok(pending?.await?) }
    }

    /// Cancels the saved preference and invalidates alarms waiting on the owning timer.
    pub fn cancel_sports_reminder(
        &self,
        key: ReminderKey,
    ) -> impl Future<Output = Result<(), Error>> + use<> {
        self.sports_state().reminders.retire();
        let write = self
            .services()
            .call(move |store| store.cancel_sports_reminder(&key));
        async move { Ok(write.await?) }
    }

    /// Retires the running foreground timer when the host is backgrounded or closed.
    pub fn quiesce_sports_reminders(&self) {
        self.sports_state().reminders.retire();
    }

    /// Reconciles foreground alarms against an accepted Sports publication.
    /// Only a current event observation can schedule an alarm, and the runtime
    /// privately re-reads its exact window and preference at the wake.
    pub fn schedule_sports_reminders(self: &Rc<Self>, snapshot: &SportsSnapshot, now: i64) {
        if snapshot.guide_read_failed() {
            // A fixture-only update cannot replace the last verified alarm plan.
            return;
        }
        let delivery = self.sports_reminder_delivery();
        let (Some(window), Delivery::Foreground) = (snapshot.window, delivery) else {
            self.sports_state().reminders.retire();
            return;
        };
        let available = snapshot.reminder_event_keys();
        let current: Vec<_> = snapshot
            .events
            .iter()
            .filter(|event| {
                available.contains(&event.key)
                    && !matches!(
                        event.status,
                        iptv_core::sports::EventStatus::Canceled
                            | iptv_core::sports::EventStatus::Postponed
                            | iptv_core::sports::EventStatus::Final
                    )
            })
            .cloned()
            .collect();
        let Some(cancel) = self
            .sports_state()
            .reminders
            .publish(window, &current, &snapshot.links)
        else {
            return;
        };
        let links = snapshot.links.clone();
        let owner = Rc::downgrade(self);
        let services = self.services();
        self.spawn(async move {
            let by_event: std::collections::BTreeMap<_, _> = current
                .iter()
                .map(|event| (event.key.clone(), event.interval))
                .collect();
            let lookup_links = links.clone();
            let publication = cancel.clone();
            let schedule = services.call(move |store| {
                if publication.is_canceled() {
                    return Ok(Vec::new());
                }
                store.reconcile_sports_reminders(now, |key| {
                    by_event
                        .get(lookup_links.canonical(key).unwrap_or(key))
                        .copied()
                        .flatten()
                })
            });
            let Ok(preferences) = schedule.await else {
                if let Some(active) = owner.upgrade() {
                    active.sports_state().reminders.retire_failed(&cancel);
                }
                return;
            };
            let by_event: std::collections::BTreeMap<_, _> =
                current.iter().map(|event| (&event.key, event)).collect();
            let mut alarms: Vec<_> = preferences
                .iter()
                .filter_map(|reminder| {
                    let key = links.canonical(&reminder.event).unwrap_or(&reminder.event);
                    let event = *by_event.get(key)?;
                    reminder.alarm(&as_original(event, &reminder.event), now, delivery)
                })
                .collect();
            alarms.sort_unstable_by(|a, b| (a.due_at, &a.key).cmp(&(b.due_at, &b.key)));
            run_alarms(owner, cancel, alarms, window, now).await;
        });
    }

    /// Resolves a tapped notification to current event details. A tap never tunes.
    pub fn resolve_sports_reminder_tap(
        &self,
        alarm: Alarm,
        window: Interval,
        now: i64,
        control: InspectionControl,
    ) -> impl Future<Output = InspectionResult<Option<Event>>> + use<> {
        let services = self.services();
        let event = self.query_sports(window, now, control);
        async move {
            let snapshot = event.await?;
            let key = alarm.key.clone();
            let saved = services
                .call(move |store| store.sports_reminder(&key))
                .await;
            if !services.is_current() {
                return Err(InspectionError::OwnerClosed);
            }
            let Some(saved) = saved.map_err(|_| InspectionError::Storage)? else {
                return Ok(None);
            };
            let key = snapshot
                .links
                .canonical(&alarm.event)
                .unwrap_or(&alarm.event);
            let event = snapshot
                .events
                .iter()
                .find(|event| &event.key == key)
                .filter(|event| {
                    alarm
                        .tap(&saved, &as_original(event, &alarm.event))
                        .is_some()
                })
                .cloned();
            Ok(event)
        }
    }
}

impl SportsSnapshot {
    /// Events with guide or fixture authority sufficient for a kickoff reminder.
    pub fn reminder_event_keys(&self) -> BTreeSet<&EventKey> {
        let mut keys: BTreeSet<_> = self
            .options
            .iter()
            .filter_map(|choice| {
                (choice.option.status == WatchStatus::Confirmed).then_some(&choice.option.event)
            })
            .collect();
        keys.extend(self.events.iter().filter_map(|event| {
            (self.complete_fixture_leagues().contains(&event.league)
                && self.fixture_event_keys().contains(&event.key))
            .then_some(&event.key)
        }));
        keys
    }
}

fn current_event<'a>(snapshot: &'a SportsSnapshot, key: &EventKey) -> Option<&'a Event> {
    let key = snapshot.links.canonical(key).unwrap_or(key);
    snapshot
        .reminder_event_keys()
        .contains(key)
        .then(|| snapshot.events.iter().find(|event| &event.key == key))
        .flatten()
}

// Portable alarms verify the original durable key. The verified redirect
// supplies current event facts without rewriting the preference or receipt.
fn as_original<'a>(event: &'a Event, original: &EventKey) -> Cow<'a, Event> {
    if event.key == *original {
        Cow::Borrowed(event)
    } else {
        let mut event = event.clone();
        event.key = original.clone();
        Cow::Owned(event)
    }
}

async fn run_alarms(
    owner: Weak<Runtime>,
    cancel: CancelToken,
    alarms: Vec<Alarm>,
    window: Interval,
    mut now: i64,
) {
    let started = crate::time::Instant::now();
    let initial = now;
    let elapsed_now = || {
        let elapsed = i64::try_from(
            crate::time::Instant::now()
                .duration_since(started)
                .as_secs(),
        )
        .unwrap_or(i64::MAX);
        initial.saturating_add(elapsed)
    };
    for alarm in alarms {
        let Some(active) = owner.upgrade().filter(|active| {
            !cancel.is_canceled() && active.sports_reminder_delivery() == alarm.delivery
        }) else {
            return;
        };
        now = now.max(elapsed_now());
        let seconds = alarm.due_at.saturating_sub(now).max(0) as u64;
        let delay = (seconds > 0).then(|| active.delay(Duration::from_secs(seconds)));
        drop(active);
        if let Some(delay) = delay
            && !wait(&cancel, delay).await
        {
            return;
        }
        let lookup = retry_lookup(
            async || {
                let Some(active) = owner.upgrade().filter(|_| !cancel.is_canceled()) else {
                    return Err(InspectionError::Canceled);
                };
                let read = active.query_sports(
                    window,
                    alarm.due_at.max(elapsed_now()),
                    InspectionControl {
                        cancel: cancel.clone(),
                        ..InspectionControl::default()
                    },
                );
                drop(active);
                let snapshot = read.await?;
                if current_event(&snapshot, &alarm.event).is_none()
                    && let Some(error) = snapshot.guide_read_error
                {
                    return Err(error);
                }
                Ok(snapshot)
            },
            async || {
                let Some(active) = owner.upgrade() else {
                    return false;
                };
                let delay = active.delay(LOOKUP_RETRY_DELAY);
                drop(active);
                wait(&cancel, delay).await
            },
        )
        .await;
        now = alarm.due_at.max(elapsed_now());
        let Some(snapshot) = lookup else {
            continue;
        };
        let Some(current) = current_event(&snapshot, &alarm.event) else {
            continue;
        };
        let Some(active) = owner.upgrade().filter(|_| !cancel.is_canceled()) else {
            return;
        };
        let delivery = active.sports_reminder_delivery();
        let services = active.services();
        let pending = alarm.clone();
        let current = as_original(current, &alarm.event).into_owned();
        let accepting = cancel.clone();
        let claim = services.call(move |store| {
            if accepting.is_canceled() {
                return Ok(false);
            }
            let Some(saved) = store.sports_reminder(&pending.key)? else {
                return Ok(false);
            };
            if !pending.is_due(&saved, &current, now, delivery) {
                return Ok(false);
            }
            store.claim_sports_alarm(&pending)
        });
        drop(active);
        if matches!(claim.await, Ok(true))
            && !cancel.is_canceled()
            && let Some(active) = owner.upgrade()
            && services.is_current()
            && active.sports_reminder_delivery() == delivery
        {
            active.emit(RuntimeEvent::SportsReminderDue(alarm));
        }
    }
}

async fn retry_lookup<T>(
    mut lookup: impl AsyncFnMut() -> InspectionResult<T>,
    mut backoff: impl AsyncFnMut() -> bool,
) -> Option<T> {
    for _ in 0..MAX_LOOKUP_RETRIES {
        match lookup().await {
            Ok(value) => return Some(value),
            Err(InspectionError::Busy | InspectionError::Deadline) => {
                if !backoff().await {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    lookup().await.ok()
}

async fn wait(cancel: &CancelToken, delay: impl Future<Output = ()>) -> bool {
    let mut canceled = pin!(cancel.canceled());
    let mut delay = pin!(delay);
    poll_fn(|cx| {
        if canceled.as_mut().poll(cx).is_ready() {
            Poll::Ready(false)
        } else {
            delay.as_mut().poll(cx).map(|()| true)
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::task::{Context, Waker};

    #[test]
    #[cfg(feature = "native")]
    fn fixture_only_publication_keeps_the_verified_alarm_plan() {
        use crate::{Ports, model::DatabaseKey};

        let directory = tempfile::tempdir().unwrap();
        let runtime = Rc::new(Runtime::new(Ports::new(directory.path().into(), |_| {
            Ok(DatabaseKey::from_bytes([0x68; 32]))
        })));
        let window = Interval::new(0, 20).unwrap();
        let verified = runtime
            .sports_state()
            .reminders
            .publish(window, &[], &EventLinks::default())
            .unwrap();
        let degraded = SportsSnapshot {
            window: Some(window),
            guide_read_error: Some(InspectionError::Deadline),
            ..Default::default()
        };

        runtime.schedule_sports_reminders(&degraded, 1);
        assert!(!verified.is_canceled());
    }

    #[test]
    fn a_failed_preference_read_releases_only_the_plan_that_started_it() {
        let state = State::default();
        let links = EventLinks::default();
        let first_window = Interval::new(0, 20).unwrap();
        let second_window = Interval::new(1, 21).unwrap();
        let first = state.publish(first_window, &[], &links).unwrap();
        let second = state.publish(second_window, &[], &links).unwrap();

        state.retire_failed(&first);
        assert!(!second.is_canceled());
        assert!(state.publish(second_window, &[], &links).is_none());

        state.retire_failed(&second);
        assert!(second.is_canceled());
        assert!(state.publish(second_window, &[], &links).is_some());
    }

    #[test]
    fn due_lookup_retries_only_transient_errors_while_the_owner_is_current() {
        fn check(
            results: impl IntoIterator<Item = InspectionResult<u8>>,
            current: bool,
            expected: Option<u8>,
            expected_delays: usize,
        ) {
            let mut results = results.into_iter();
            let delays = Cell::new(0);
            let retry = retry_lookup(
                async || results.next().expect("lookup exceeded its retry budget"),
                async || {
                    delays.set(delays.get() + 1);
                    current
                },
            );
            assert_eq!(
                pin!(retry).poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(expected)
            );
            assert_eq!(delays.get(), expected_delays);
            assert!(results.next().is_none(), "one lookup was skipped");
        }

        check(
            [
                Err(InspectionError::Busy),
                Err(InspectionError::Deadline),
                Ok(7),
            ],
            true,
            Some(7),
            2,
        );
        check([Err(InspectionError::OwnerClosed)], true, None, 0);
        check([Err(InspectionError::Busy)], false, None, 1);
        check(
            std::array::from_fn::<_, 3, _>(|_| Err(InspectionError::Busy)),
            true,
            None,
            2,
        );
    }
}
