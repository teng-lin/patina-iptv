//! Optional confirmation for Android TV's Back from the navigation rail.

use std::time::Duration;

use iptv_core::capabilities::Host;
use iptv_settings::{Target, keys};
use nsh_core::prelude::*;

use crate::kit::i18n::tr;

const WINDOW_MS: u64 = 2_000;
fn prompt() -> &'static str {
    tr("Press Back again to exit")
}

pub(crate) fn offered(host: Host) -> bool {
    crate::kit::input::double_back_offered(host)
}

pub(crate) fn enabled(owner: Owner) -> bool {
    offered(crate::wiring::device::host())
        && crate::wiring::settings_wiring::read(owner)
            .bool(keys::DOUBLE_BACK_TO_EXIT, &Target::Global)
}

/// Consume the first Back. A second Back in the window falls through the
/// platform handler so Android returns to the launcher normally.
pub(crate) fn press(ui: nsh_core::prelude::Owner) -> bool {
    let now = crate::root::shared::now_ms(ui);
    if crate::root::chrome::exit_deadline_untracked(ui).is_some_and(|at| now < at) {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::SetExitDeadline(None),
        );
        return false;
    }

    let recommended = crate::wiring::device::recommended();
    let window = WINDOW_MS
        .max(recommended.controls_ms)
        .max(recommended.text_ms);
    let deadline = now.saturating_add(window);
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::SetExitDeadline(Some(deadline)),
    );
    announce_for_accessibility(prompt());
    ui.run(|| {
        let _timer = set_timeout(Duration::from_millis(window), move || {
            if crate::root::chrome::exit_deadline_untracked(ui) == Some(deadline) {
                crate::root::chrome::apply(
                    ui,
                    crate::root::chrome::ChromeCommand::SetExitDeadline(None),
                );
            }
        });
    });
    true
}

pub(crate) fn layer(chrome: crate::stores::chrome::ChromeStore) -> AnyElement {
    let text = move || {
        chrome
            .exit_deadline()
            .is_some()
            .then(|| prompt().to_owned())
    };
    #[cfg(feature = "mixed-screens")]
    if let Some(render) = crate::mixed::exit_confirmation_renderer() {
        return crate::kit::toast::mixed_line("exit-confirmation", text, render).into_element();
    }
    crate::kit::toast::line("exit-confirmation", text).into_element()
}
