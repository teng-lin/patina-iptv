//! Shared routes into library screens and the runtime's parental gate.

use iptv_core::parental::Target;
use iptv_presentation::browse::SectionMenu;
use iptv_runtime::model::SourceId;
use nsh_core::prelude::Owner;

use crate::root::parental::protected_settings;
pub(crate) use crate::root::parental::{request, request_if};

/// Runs `then` now, or after the PIN while the settings are protected and locked.
pub(crate) fn settings_guarded(owner: Owner, then: impl FnOnce() + 'static) {
    if crate::wiring::runtime_owner::runtime()
        .parental_settings_guard(iptv_runtime::parental::SettingsGuard::SettingsArea)
    {
        protected_settings(owner, then);
    } else {
        then();
    }
}

// Guide settings opens the shown playlist's editors, or the playlist
// picker when no source is currently selected.
pub(crate) fn guide_sources(ui: nsh_core::prelude::Owner, playlist: Option<SourceId>) {
    if let Some(playlist) = playlist {
        crate::root::epg_sources::open(ui, playlist);
    } else {
        crate::root::playlists::open(ui);
    }
}

pub(crate) fn add_playlist(ui: nsh_core::prelude::Owner) {
    if crate::wiring::runtime_owner::runtime()
        .parental_settings_guard(iptv_runtime::parental::SettingsGuard::ConfiguredPin)
    {
        request(ui, Target::settings(), move || {
            crate::root::wizard::open_add(ui)
        });
    } else {
        crate::root::wizard::open_add(ui);
    }
}

/// Opens the playlist manager above the Settings screen.
pub(crate) fn manage_playlists(owner: Owner) {
    crate::root::playlists::choose_for_management(owner);
}

pub(crate) fn reorder_playlists(ui: nsh_core::prelude::Owner) {
    crate::root::organization::open_playlist_reorder(ui, None);
}

// Shell dispatch entry points exposed to feature trees without naming `shell/`.
pub(crate) use crate::root::chooser::{
    close as close_chooser, open as open_chooser, open_remove_missing,
};

pub(crate) use crate::shell::app::{guide_chrome_pointer_events, pointer_moved};
pub(crate) use crate::shell::back::ask_before_leaving;
#[cfg(feature = "mixed-screens")]
pub(crate) use crate::shell::mixed::{bind_pip_controls, pip_controls_renderer};

pub(crate) use iptv_presentation::chooser::Kind as ChooserKind;

/// Stable source-scoped identity; on-demand content uses the global size.
pub(crate) fn picture_identity(owner: Owner, surface: usize) -> Option<String> {
    if surface == 0 && crate::playback::on_demand::active(owner) {
        return None;
    }
    let key = crate::root::player::player(owner)
        .stream(surface)
        .key
        .get()?;
    let schedule = crate::wiring::runtime_owner::schedule();
    let channel = schedule.find_channel(&key)?;
    let identity =
        crate::wiring::runtime_owner::runtime().search_channel_identity(&*schedule, channel)?;
    Some(serde_json::json!([identity.source, identity.incarnation(), identity.content]).to_string())
}

/// The current picture size's name (the control row shows it).
pub(crate) fn picture_name(owner: Owner) -> &'static str {
    let ch =
        crate::root::player::surface(owner).and_then(|surface| picture_identity(owner, surface));
    crate::kit::i18n::picture_label(crate::root::shared::picture_for_channel(
        owner,
        ch.as_deref(),
    ))
}
#[cfg(feature = "test-support")]
pub(crate) use crate::root::menu::perform as perform_menu;
pub(crate) use crate::root::menu::{
    close as close_menu, empty_group_settings_available, has_group_options,
    offer_external_player_reset, open as open_menu, open_at as open_menu_at,
    open_channel as open_channel_menu, open_empty_group_settings, open_group_options,
    open_playlist_options, open_playlist_order, open_timeline_context,
};
pub(crate) use crate::shell::desktop::{
    close_after_shutdown, focus_main, keep_reachable as keep_window_reachable, main_hidden,
    pointer_entered, pointer_forget, show_main, with_window,
};
pub(crate) use crate::shell::input::{
    bind as bind_input, context as input_context, touched, window as input_window,
};
pub(crate) use crate::shell::keymap::media_toggle_override;

pub(crate) use crate::shell::overlays::{any_overlay_open, overlay_open, top_overlay};
pub(crate) use crate::shell::startup_view::set_restore_available;

/// Whether the active guide uses the video plane as a backdrop instead of a preview.
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_backdrop() -> bool {
    crate::mixed::custom_surface("guide-backdrop")
}

/// Whether that guide keeps the video in the ordinary preview corner and
/// paints the rest of the page itself.
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_corner() -> bool {
    guide_backdrop() && crate::mixed::custom_surface("guide-preview")
}

/// Whether the guide wants channels down to the bottom of any window, not a
/// fixed number of them.
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_fills() -> bool {
    crate::mixed::custom_surface("guide-rows")
}

/// Whether the guide has a page of its own for a TV.
pub(crate) fn guide_tv() -> bool {
    #[cfg(feature = "mixed-screens")]
    if nsh_core::prelude::idiom() == nsh_core::platform::Idiom::Tv {
        return guide_backdrop() && crate::mixed::custom_surface("guide-tv");
    }
    false
}

/// Where such a guide has its corner picture (x, y, width, height): inside the
/// part every TV shows, right of the guide's own rail.
#[cfg(feature = "mixed-screens")]
pub(crate) fn tv_picture() -> Option<(f32, f32, f32, f32)> {
    if !(guide_tv() && guide_corner()) {
        return None;
    }
    let window = crate::kit::viewport::size();
    let across = window.width.0 / 960.0;
    let left = if guide_rail() { 108.0 } else { 48.0 };
    let width = (272.0 * across).round();
    Some((
        (left * across).round(),
        (window.height.0 * 0.05).round(),
        width,
        (width * 9.0 / 16.0).round(),
    ))
}

/// Who draws the menu of sections. Every other rule about Patina's rail over
/// the guide follows from this one. The rail keeps the focus and the commands
/// where the guide draws the menu, but takes no space.
pub(crate) fn section_menu() -> SectionMenu {
    #[cfg(feature = "mixed-screens")]
    if guide_backdrop() {
        if crate::mixed::custom_surface("guide-rail") {
            return SectionMenu::Side;
        }
        if crate::mixed::custom_surface("guide-menu") {
            return SectionMenu::Top;
        }
    }
    SectionMenu::Patina
}

/// Whether the guide draws a rail that the Sports hub shows too.
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_rail() -> bool {
    section_menu() == SectionMenu::Side
}
