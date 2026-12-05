//! Where a resolved key goes: the platform's Back takes a short Back; a
//! Long Back acts here and its release takes no step back.

use std::time::Duration;

use iptv_nav::{Action, BackGuard, Press, RemoteKey};
use nsh_core::prelude::*;

/// Where a resolved key goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// The app applies it.
    Apply,
    /// A short Back: the platform's Back handler (`on_back_press` →
    /// `go_back`) takes that step; applying it too would go back twice.
    Platform,
    /// A Long Back: the app applies it, and the platform's Back that
    /// follows on release is swallowed.
    ApplyAndSwallow,
}

fn route(key: RemoteKey, press: Press) -> Route {
    match (key, press) {
        (RemoteKey::Back, Press::Short) => Route::Platform,
        (RemoteKey::Back, Press::Long) => Route::ApplyAndSwallow,
        _ => Route::Apply,
    }
}

pub(super) fn act(
    ui: nsh_core::prelude::Owner,
    key: RemoteKey,
    press: Press,
    action: Action,
    repeat: bool,
) {
    match route(key, press) {
        // The platform's Back steps back; it is still a key, so the app
        // leaves touch or pointer mode (a TV hides its visible Back again).
        Route::Platform => crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::SetInput(crate::Input::Keys),
        ),
        Route::Apply => super::apply(ui, key, press, action, repeat),
        Route::ApplyAndSwallow => {
            arm_back_guard(ui);
            super::apply(ui, key, press, action, repeat);
        }
    }
}

/// A Long Back acted: its release must not also go back (`lib.rs`
/// `bind_back`), unless no release comes in time.
pub(super) fn swallow_release(ui: nsh_core::prelude::Owner) {
    arm_back_guard(ui);
}

fn arm_back_guard(ui: nsh_core::prelude::Owner) {
    let now = crate::root::shared::now_ms(ui);
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::BackGuardLongBack(now),
    );
    let wait = Duration::from_millis(BackGuard::TIMEOUT_MS);
    let _task = set_timeout(wait, move || {
        if crate::root::chrome::back_guard_armed(ui) {
            let now = crate::root::shared::now_ms(ui);
            if crate::root::chrome::expire_back_guard(ui, now) {
                log::info!("iptv long back: no release came");
            }
        }
    });
}

/// The platform's Back (`on_back_press`): `true` when it is the release of
/// a Long Back that acted, which takes no step back.
pub(crate) fn swallow_back(ui: nsh_core::prelude::Owner) -> bool {
    if !crate::root::chrome::back_guard_armed(ui) {
        return false;
    }
    let now = crate::root::shared::now_ms(ui);
    let swallow = crate::root::chrome::take_back_guard(ui, now);
    if swallow {
        log::info!("iptv back: released after a long back; no step back");
    }
    swallow
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_as_a_key_acts_only_when_long() {
        assert_eq!(route(RemoteKey::Back, Press::Short), Route::Platform);
        assert_eq!(route(RemoteKey::Back, Press::Long), Route::ApplyAndSwallow);
        assert_eq!(route(RemoteKey::Left, Press::Long), Route::Apply);
        assert_eq!(route(RemoteKey::Ok, Press::Short), Route::Apply);
    }
}
