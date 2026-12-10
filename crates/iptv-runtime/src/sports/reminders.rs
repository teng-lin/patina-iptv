//! Durable kickoff preferences and owner-bound foreground notification scheduling.
use super::{SportsSnapshot, fixtures::FixtureCoverage};
use crate::inspection::{InspectionControl, InspectionError, InspectionResult};
use crate::{Error, Runtime, RuntimeEvent};
use iptv_core::sports::{
    Event, EventKey, Interval, WatchStatus,
    reminders::{Alarm, Delivery, Reminder, ReminderKey},
};
use iptv_import::CancelToken;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::task::Poll;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct State(RefCell<Option<ActivePlan>>);

struct ActivePlan {
    cancel: CancelToken,
    window: Interval,
    events: Vec<(EventKey, Interval)>,
}

impl State {
    pub(crate) fn retire(&self) {
        let old = self.0.borrow_mut().take();
        if let Some(old) = old {
            old.cancel.cancel();
        }
    }

    fn publish(&self, window: Interval, events: &[Event]) -> Option<CancelToken> {
        let mut schedule: Vec<_> = events
            .iter()
            .filter_map(|event| event.interval.map(|interval| (event.key.clone(), interval)))
            .collect();
        schedule.sort_unstable();
        let mut active = self.0.borrow_mut();
        if active
            .as_ref()
            .is_some_and(|plan| plan.window == window && plan.events == schedule)
        {
            return None;
        }
        let cancel = CancelToken::new();
        let old = active.replace(ActivePlan {
            cancel: cancel.clone(),
            window,
            events: schedule,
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
    ) -> impl Future<Output = Result<Reminder, Error>> + use<> {
        let services = self.services();
        let mut bytes = [0u8; 16];
        let key = (services.ports().entropy)(&mut bytes)
            .map(|()| ReminderKey(bytes.iter().map(|byte| format!("{byte:02x}")).collect()))
            .map_err(|_| Error::unavailable("could not assign Sports reminder identity"));
        self.sports_reminders.retire();
        let pending = key.map(|key| {
            services.call(move |store| store.upsert_sports_reminder(&key, &event, lead_seconds))
        });
        async move { Ok(pending?.await?) }
    }

    /// Cancels the saved preference and invalidates alarms waiting on the owning timer.
    pub fn cancel_sports_reminder(
        &self,
        key: ReminderKey,
    ) -> impl Future<Output = Result<(), Error>> + use<> {
        self.sports_reminders.retire();
        let write = self
            .services()
            .call(move |store| store.cancel_sports_reminder(&key));
        async move { Ok(write.await?) }
    }

    /// Retires the running foreground timer when the host is backgrounded or closed.
    pub fn quiesce_sports_reminders(&self) {
        self.sports_reminders.retire();
    }

    /// Reconciles foreground alarms against an accepted Sports publication.
    /// Only a current event observation can schedule an alarm, and the runtime
    /// privately re-reads its exact window and preference at the wake.
    pub fn schedule_sports_reminders(self: &Rc<Self>, snapshot: &SportsSnapshot, now: i64) {
        let delivery = self.sports_reminder_delivery();
        let (Some(window), Delivery::Foreground) = (snapshot.window, delivery) else {
            self.sports_reminders.retire();
            return;
        };
        let available = available_events(snapshot);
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
        let Some(cancel) = self.sports_reminders.publish(window, &current) else {
            return;
        };
        let schedule = self.list_sports_reminders();
        let owner = Rc::downgrade(self);
        self.spawn(async move {
            let Ok(preferences) = schedule.await else {
                return;
            };
            let by_event: std::collections::BTreeMap<_, _> =
                current.iter().map(|event| (&event.key, event)).collect();
            let mut alarms: Vec<_> = preferences
                .iter()
                .filter_map(|reminder| {
                    let event = *by_event.get(&reminder.event)?;
                    reminder.alarm(event, now, delivery)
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
            Ok(snapshot
                .events
                .iter()
                .find_map(|event| alarm.tap(&saved, event))
                .cloned())
        }
    }
}

fn available_events(snapshot: &SportsSnapshot) -> BTreeSet<&EventKey> {
    let mut keys: BTreeSet<_> = snapshot
        .options
        .iter()
        .filter_map(|choice| {
            (choice.option.status == WatchStatus::Confirmed).then_some(&choice.option.event)
        })
        .collect();
    if snapshot.fixture_coverage == FixtureCoverage::Complete {
        keys.extend(snapshot.fixture_events.iter());
    }
    keys
}

fn current_event<'a>(snapshot: &'a SportsSnapshot, key: &EventKey) -> Option<&'a Event> {
    available_events(snapshot)
        .contains(key)
        .then(|| snapshot.events.iter().find(|event| &event.key == key))
        .flatten()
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
    for alarm in alarms {
        let Some(active) = owner.upgrade().filter(|active| {
            !cancel.is_canceled() && active.sports_reminder_delivery() == alarm.delivery
        }) else {
            return;
        };
        let seconds = alarm.due_at.saturating_sub(now).max(0) as u64;
        let delay = (seconds > 0).then(|| active.delay(Duration::from_secs(seconds)));
        drop(active);
        if let Some(delay) = delay
            && !wait(&cancel, delay).await
        {
            return;
        }
        let Some(active) = owner.upgrade().filter(|_| !cancel.is_canceled()) else {
            return;
        };
        let elapsed = i64::try_from(
            crate::time::Instant::now()
                .duration_since(started)
                .as_secs(),
        )
        .unwrap_or(i64::MAX);
        now = alarm.due_at.max(initial.saturating_add(elapsed));
        let read = active.query_sports(
            window,
            now,
            InspectionControl {
                cancel: cancel.clone(),
                ..InspectionControl::default()
            },
        );
        drop(active);
        let Ok(snapshot) = read.await else {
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
        let current = current.clone();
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
