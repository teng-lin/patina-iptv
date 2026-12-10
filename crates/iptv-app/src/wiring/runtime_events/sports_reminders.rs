//! Native foreground delivery of durable Sports reminder preferences.

use std::{cell::RefCell, rc::Rc};

use iptv_core::sports::{
    Interval,
    reminders::{Alarm, Delivery, ReminderKey},
};
use iptv_import::CancelToken;
use iptv_runtime::inspection::InspectionControl;
use nsh_core::{notifications::Notification, platform::Lifecycle, prelude::*};

const DAY: i64 = 86_400;
const PREFIX: &str = "patina-sports-";

#[derive(Clone)]
struct Refresh(Rc<RefCell<Option<CancelToken>>>);

fn window(now: i64) -> Option<Interval> {
    let day = now.div_euclid(DAY) * DAY;
    Interval::new(day.checked_sub(DAY)?, day.checked_add(8 * DAY)?)
}

/// Hooks the owning window's lifecycle, guide publication and notification taps.
pub(crate) fn bind(ui: Owner) {
    let owner = crate::wiring::runtime_owner::runtime();
    if owner.sports_reminder_delivery() == Delivery::Unavailable {
        return;
    }
    let slot: Rc<RefCell<Option<CancelToken>>> = Rc::default();
    provide_context(Refresh(Rc::clone(&slot)));
    let retired = Rc::clone(&owner);
    cleanup(move || {
        if let Some(cancel) = slot.borrow_mut().take() {
            cancel.cancel();
        }
        retired.quiesce_sports_reminders();
    });
    effect(move || {
        let _ = crate::root::shared::data_version(ui);
        let visible = lifecycle() != Lifecycle::Background;
        let ready = crate::root::shared::library_catalog_shown(ui);
        if visible && ready {
            refresh(ui);
        } else {
            owner.quiesce_sports_reminders();
        }
    });
    crate::wiring::tasks::spawn_in_app(async move {
        loop {
            let id = next_notification_press().await;
            if !ui.is_live() || id.is_empty() {
                return;
            }
            if let Some(key) = reminder_key(&id) {
                open_saved(ui, key).await;
            }
        }
    });
}

/// Reconciles the current schedule after a saved reminder edit or guide refresh.
pub(crate) fn refresh(ui: Owner) {
    let Some(Refresh(slot)) = ui.run(use_context::<Refresh>) else {
        return;
    };
    let owner = crate::wiring::runtime_owner::runtime();
    let now = crate::kit::clock::wall_unix();
    let Some(window) = window(now) else {
        return;
    };
    let control = InspectionControl::default();
    let cancel = control.cancel.clone();
    if let Some(previous) = slot.borrow_mut().replace(cancel.clone()) {
        previous.cancel();
    }
    crate::wiring::tasks::spawn_in_app(async move {
        let Ok(preferences) = owner.list_sports_reminders().await else {
            return;
        };
        if preferences.is_empty() || cancel.is_canceled() || !ui.is_live() {
            return;
        }
        let Ok(snapshot) = owner.query_sports(window, now, control).await else {
            return;
        };
        if !cancel.is_canceled() && ui.is_live() && ui.run(lifecycle) != Lifecycle::Background {
            owner.schedule_sports_reminders(&snapshot, now);
        }
    });
}

fn notification_id(key: &ReminderKey) -> String {
    format!("{PREFIX}{}", key.0)
}

fn reminder_key(id: &str) -> Option<ReminderKey> {
    let key = id.strip_prefix(PREFIX)?;
    (key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| ReminderKey(key.to_owned()))
}

/// Asks once after an explicit request to save a reminder.
pub(crate) fn request_permission() {
    crate::wiring::tasks::spawn_in_app(async {
        let _ = request_notification_permission().await;
    });
}

/// Closes any displayed notification for the canceled preference.
pub(crate) fn close(key: &ReminderKey) {
    close_notification(notification_id(key));
}

/// Delivers only the matchup and kickoff. The runtime has already claimed
/// this alarm exactly once and verified that this firing is still due.
pub(super) fn due(ui: Owner, alarm: Alarm) {
    let owner = crate::wiring::runtime_owner::runtime();
    let now = crate::kit::clock::wall_unix();
    let Some(window) = window(now) else {
        return;
    };
    crate::wiring::tasks::spawn_in_app(async move {
        let event = owner
            .resolve_sports_reminder_tap(alarm.clone(), window, now, InspectionControl::default())
            .await;
        let Ok(Some(event)) = event else {
            return;
        };
        if !ui.is_live()
            || ui.run(lifecycle) == Lifecycle::Background
            || event.interval.map(Interval::start) != Some(alarm.kickoff)
        {
            return;
        }
        let title = iptv_presentation::sports::event_title(&event);
        let title = if title.is_empty() {
            crate::kit::i18n::tr("Sports").to_owned()
        } else {
            title
        };
        let kickoff = crate::kit::clock::label(alarm.kickoff, now);
        let notification = Notification::new(notification_id(&alarm.key), &title, &kickoff);
        if !show_notification(notification).await && ui.is_live() {
            ui.run(|| crate::kit::toast::notify_on(0, &format!("{title} · {kickoff}")));
        }
    });
}

async fn open_saved(ui: Owner, key: ReminderKey) {
    let owner = crate::wiring::runtime_owner::runtime();
    let now = crate::kit::clock::wall_unix();
    let Some(window) = window(now) else {
        return;
    };
    let Ok(preferences) = owner.list_sports_reminders().await else {
        return;
    };
    let Some(saved) = preferences.into_iter().find(|item| item.key == key) else {
        return;
    };
    let Ok(snapshot) = owner
        .query_sports(window, now, InspectionControl::default())
        .await
    else {
        return;
    };
    // An earlier notification can be opened after its kickoff was corrected.
    // The non-reused reminder key identifies the saved fixture, not a channel.
    if ui.is_live()
        && let Some(event) = snapshot.events.iter().find(|event| {
            event.key == saved.event && event.status != iptv_core::sports::EventStatus::Canceled
        })
        && owner.list_sports_reminders().await.is_ok_and(|current| {
            current
                .iter()
                .any(|item| item.key == key && item.event == event.key)
        })
        && ui.is_live()
    {
        ui.run(|| {
            if crate::root::sports::open_event(ui, &event.key)
                && let Some(store) = crate::root::sports::store(ui)
            {
                store.show_details(event.key.clone(), false);
            }
        });
    }
}
