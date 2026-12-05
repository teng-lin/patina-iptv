//! Optional confirmation for Android TV's Back from the navigation rail.

use std::time::Duration;

use iptv_core::capabilities::Host;
use iptv_settings::{Target, keys};
use nsh_core::prelude::*;

use crate::{Ui, kit::i18n::tr};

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
pub(crate) fn press(ui: Ui) -> bool {
    let now = ui.now_ms();
    if ui
        .chrome
        .exit_deadline
        .with_untracked(|at| at.is_some_and(|at| now < at))
    {
        ui.chrome.exit_deadline.set(None);
        return false;
    }

    let recommended = crate::wiring::device::recommended();
    let window = WINDOW_MS
        .max(recommended.controls_ms)
        .max(recommended.text_ms);
    let deadline = now.saturating_add(window);
    ui.chrome.exit_deadline.set(Some(deadline));
    announce_for_accessibility(prompt());
    ui.owner.run(|| {
        let _timer = set_timeout(Duration::from_millis(window), move || {
            if ui.chrome.exit_deadline.get_untracked() == Some(deadline) {
                ui.chrome.exit_deadline.set(None);
            }
        });
    });
    true
}

pub(crate) fn layer(chrome: crate::ChromeUi) -> impl IntoElement {
    crate::kit::toast::line("exit-confirmation", move || {
        chrome
            .exit_deadline
            .with(Option::is_some)
            .then(|| prompt().to_owned())
    })
}
