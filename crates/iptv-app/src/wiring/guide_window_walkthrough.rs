//! Explicit synthetic walkthrough of the real App. Absent from release builds.
use nsh_core::prelude::*;
use std::time::Duration;
pub fn bind(ui: nsh_core::prelude::Owner) {
    if !crate::host::PLAYER_POPUPS || std::env::var_os("PATINA_GUIDE_WINDOW_WALKTHROUGH").is_none()
    {
        return;
    }
    let _guide = set_timeout(Duration::from_secs(2), move || {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::Restore(
                crate::ViewMode::Guide,
            )),
        );
        println!("DEMO: the actual guide; the main channel continues in its preview");
    });
    let _menu = set_timeout(Duration::from_secs(4), move || {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::Restore(
                crate::ViewMode::Guide,
            )),
        );
        let schedule = crate::wiring::runtime_owner::schedule();
        if let Some(channel) = std::env::var("PATINA_GUIDE_SECOND_KEY")
            .ok()
            .and_then(|key| schedule.find_channel(&key))
        {
            crate::wiring::navigation::open_menu_at(ui, channel);
        }
        println!("DEMO: channel context menu offers Open in new window");
    });
    let _open = set_timeout(Duration::from_secs(9), move || {
        crate::wiring::navigation::perform_menu(
            ui,
            iptv_presentation::menu::MenuItem::WatchInNewWindow,
        );
        println!("DEMO: channel two plays in a new window; main playback unchanged");
    });
    let _next_menu = set_timeout(Duration::from_secs(14), move || {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::Restore(
                crate::ViewMode::Guide,
            )),
        );
        let schedule = crate::wiring::runtime_owner::schedule();
        if let Some(channel) = std::env::var("PATINA_GUIDE_THIRD_KEY")
            .ok()
            .and_then(|key| schedule.find_channel(&key))
        {
            crate::wiring::navigation::open_menu_at(ui, channel);
        }
    });
    let _next = set_timeout(Duration::from_secs(18), move || {
        crate::wiring::navigation::perform_menu(
            ui,
            iptv_presentation::menu::MenuItem::WatchInNewWindow,
        );
        println!("DEMO: two independent windows and the original guide/player in one process");
    });
}
