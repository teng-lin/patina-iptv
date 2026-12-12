//! Notification permission is independent of the durable reminder preference.

use iptv_core::sports::reminders::{Reminder, ReminderKey};
use nsh_core::{notifications::NotificationPermission, platform::Lifecycle, prelude::*};

use crate::kit::{i18n::tr, sports_words::reminder_set_for};

#[derive(Clone, Copy)]
pub(super) struct Permission {
    current: Signal<Option<(u64, NotificationPermission)>>,
    check: Stored<u64>,
    enabling: Stored<bool>,
}

struct Saved {
    reminders: Signal<Vec<Reminder>>,
    key: ReminderKey,
    time: i64,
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
        time: i64,
    ) {
        self.refresh(
            ui,
            Some(Saved {
                reminders,
                key,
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
                    time,
                }) = saved
                    && reminders.with_untracked(|reminders| reminders.iter().any(|r| r.key == key))
                {
                    if status == NotificationPermission::Granted {
                        crate::kit::toast::notify(&reminder_set_for(time));
                    } else {
                        crate::kit::toast::notify(tr("Notifications are off"));
                    }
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
