//! Notification permission is independent of the durable reminder preference.

use iptv_core::sports::{
    LeagueKey,
    reminders::{Reminder, ReminderKey},
};
use iptv_runtime::sports::ReminderTime;
use nsh_core::{notifications::NotificationPermission, platform::Lifecycle, prelude::*};

use crate::kit::{i18n::tr, reminder_words};

#[derive(Clone, Copy)]
pub(super) struct Permission {
    current: Signal<Option<(u64, NotificationPermission)>>,
    check: Stored<u64>,
    enabling: Stored<bool>,
}

struct Saved {
    reminders: Signal<Vec<Reminder>>,
    key: ReminderKey,
    league: LeagueKey,
    time: ReminderTime,
}

impl Permission {
    pub(super) fn new(ui: Owner, enabled: Signal<bool>) -> Self {
        let permission = Self {
            current: signal(None),
            check: stored(0),
            enabling: stored(false),
        };
        effect(move || {
            if lifecycle() == Lifecycle::Active && enabled.get() {
                permission.refresh(ui, None);
            }
        });
        permission
    }

    pub(super) fn status(self) -> Option<NotificationPermission> {
        self.current.get().map(|(_, status)| status)
    }

    pub(super) fn saved(
        self,
        ui: Owner,
        reminders: Signal<Vec<Reminder>>,
        key: ReminderKey,
        league: LeagueKey,
        time: ReminderTime,
    ) {
        self.refresh(
            ui,
            Some(Saved {
                reminders,
                key,
                league,
                time,
            }),
        );
    }

    fn refresh(self, ui: Owner, saved: Option<Saved>) {
        let check = self.check.with(|check| {
            *check = check.wrapping_add(1);
            *check
        });
        crate::wiring::tasks::spawn_in_app(async move {
            let status = notification_permission().await;
            if !ui.is_live() {
                return;
            }
            ui.run(|| {
                // A resume or a save can complete while an earlier query
                // is still in flight. Keep the most recent answer available.
                let status = match self.current.get_untracked() {
                    Some((answered, newer)) if answered > check => newer,
                    _ => {
                        self.current.set(Some((check, status)));
                        status
                    }
                };
                if let Some(Saved {
                    reminders,
                    key,
                    league,
                    time,
                }) = saved
                    && let Some(lead) = reminders.with_untracked(|items| {
                        items
                            .iter()
                            .find(|reminder| reminder.key == key)
                            .map(|reminder| reminder.lead_seconds)
                    })
                {
                    let message = if status == NotificationPermission::Granted {
                        let now = crate::kit::clock::wall_unix();
                        reminder_words::saved(time, &league, lead, now, true)
                    } else {
                        tr("Reminder saved").to_owned()
                    };
                    crate::kit::toast::notify(&message);
                }
            });
        });
    }

    pub(super) fn enable(self, ui: Owner) {
        if self.enabling.with(|busy| std::mem::replace(busy, true)) {
            return;
        }
        crate::wiring::tasks::spawn_in_app(async move {
            match notification_permission().await {
                NotificationPermission::Default => {
                    let _ = request_notification_permission().await;
                }
                NotificationPermission::Denied => {
                    crate::host::open_notification_settings().await;
                }
                _ => {}
            }
            if ui.is_live() {
                self.enabling.with(|busy| *busy = false);
                self.refresh(ui, None);
            }
        });
    }
}
