//! Shared routes into library screens and the runtime's parental gate.

use iptv_core::parental::Target;
use iptv_presentation::parental::Phase;
use iptv_runtime::model::SourceId;

use crate::Ui;

/// Always re-resolve durable ancestry before executing a content action.
pub(crate) fn request(screens: crate::ScreensUi, target: Target, done: impl FnOnce() + 'static) {
    request_if(screens, target, || true, done);
}

/// A superseded content choice must not open a late PIN prompt or resume it.
pub(crate) fn request_if(
    ui: crate::ScreensUi,
    target: Target,
    current: impl Fn() -> bool + 'static,
    done: impl FnOnce() + 'static,
) {
    let ticket = ui.parental.begin_gate();
    let current: std::rc::Rc<dyn Fn() -> bool> = std::rc::Rc::new(current);
    crate::wiring::tasks::spawn_in_app(async move {
        let owner = crate::wiring::runtime_owner::runtime();
        let result = owner.parental_check(&target).await;
        if !ui.parental.is_gate_current(ticket) || !current() {
            return;
        }
        let check = std::rc::Rc::clone(&current);
        let done = move || {
            if ui.parental.is_live() && check() {
                done();
            }
        };
        match result {
            Ok(()) => done(),
            Err(iptv_runtime::parental::Error::Locked) => {
                let phase = if owner.parental_has_pin() {
                    Phase::Unlock
                } else {
                    Phase::New
                };
                crate::screens::parental_view::show_if(ui, target, phase, current, done);
            }
            Err(_) => {
                crate::kit::toast::notify(crate::kit::i18n::tr("Parental settings are unavailable"))
            }
        }
    });
}
/// Runs `then` now, or after the PIN while the settings are protected
/// and locked.
pub(crate) fn settings_guarded(ui: crate::ScreensUi, then: impl FnOnce() + 'static) {
    if crate::wiring::settings::choice(iptv_settings::keys::PARENTAL_REQUIRE_PIN_FOR)
        == "blocked_content_and_settings"
        && !crate::wiring::runtime_owner::runtime().parental_settings_allowed()
    {
        crate::screens::parental_view::protected_settings(ui, then);
    } else {
        then();
    }
}

// Guide settings opens the shown playlist's editors, or the playlist
// picker when no source is currently selected.
pub(crate) fn guide_sources(ui: Ui, playlist: Option<SourceId>) {
    if let Some(playlist) = playlist {
        crate::library_ui::epg_sources_view::open(ui.screens, playlist);
    } else {
        crate::library_ui::playlists_view::open(ui);
    }
}

pub(crate) fn add_playlist(ui: Ui) {
    if crate::wiring::runtime_owner::runtime().parental_has_pin()
        && !crate::wiring::runtime_owner::runtime().parental_settings_allowed()
    {
        request(ui.screens, Target::settings(), move || {
            crate::library_ui::wizard_view::open_add(ui)
        });
    } else {
        crate::library_ui::wizard_view::open_add(ui);
    }
}

/// Opens the playlist manager above the Settings screen.
pub(crate) fn manage_playlists(screens: crate::ScreensUi) {
    crate::library_ui::playlists_view::choose_for_management(screens);
}

pub(crate) fn reorder_playlists(ui: Ui) {
    crate::library_ui::organization_view::open_playlist_reorder(ui, None);
}

// Shell dispatch entry points exposed to feature trees without naming `shell/`.
pub(crate) use crate::shell::app::guide_layer;
pub(crate) use crate::shell::app::{guide_chrome_pointer_events, pointer_moved, toggle_panels};
pub(crate) use crate::shell::back::ask_before_leaving;
pub(crate) use crate::shell::chooser::{
    Kind as ChooserKind, close as close_chooser, layer as chooser_layer, open as open_chooser,
    open_more as open_more_chooser, open_remove_missing, picture_identity, picture_name,
    show_receivers as show_cast_receivers,
};
pub(crate) use crate::shell::desktop::{
    close_after_shutdown, focus_main, keep_reachable as keep_window_reachable, main_hidden,
    pointer_entered, pointer_forget, show_main, with_window,
};
pub(crate) use crate::shell::input::{
    bind as bind_input, context as input_context, window as input_window,
};
#[cfg(feature = "test-support")]
pub(crate) use crate::shell::menu_view::perform as perform_menu;
pub(crate) use crate::shell::menu_view::{
    close as close_menu, empty_group_settings_available, group_order_label, has_group_options,
    layer as menu_layer, offer_external_player_reset, open as open_menu, open_at as open_menu_at,
    open_channel as open_channel_menu, open_empty_group_settings, open_group_options,
    open_playlist_options, open_playlist_order, open_timeline_context,
};
pub(crate) use crate::shell::remote_editor::{media_toggle_override, open as open_remote_editor};
pub(crate) use crate::shell::startup_view::set_restore_available;
