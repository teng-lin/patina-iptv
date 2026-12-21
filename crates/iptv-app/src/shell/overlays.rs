//! Everything that opens above the guide and the video, in one list.
//!
//! Each screen keeps its own state and its own `is_open`; this module
//! wires [`Overlay`] to the live screens so code that asks "is something
//! open over the video?" asks one question instead of listing the screens
//! again (and forgetting the newest).
//!
//! The order of [`Overlay::ALL`] is the layers', topmost first
//! (`ui_layers` mounts them bottom to top). Key routing
//! (`input::context`) and Back (`go_back`) use that same topmost query.

use nsh_core::prelude::Owner;

pub(crate) use crate::kit::overlay::Overlay;
use crate::stores::window::WindowSet;

impl Overlay {
    /// Whether it is open (a tracked read, like each screen's `is_open`).
    pub(crate) fn is_open(self, owner: Owner) -> bool {
        match self {
            Overlay::QuitConfirm => crate::shell::desktop::quit_confirm::is_open(owner),
            Overlay::Leave => crate::root::chooser::is_open(owner, true),
            Overlay::KeepPictureMode => crate::root::rate_match::prompt_open(owner),
            Overlay::StoreStartupFailure => crate::root::chrome::has_store_startup_failure(owner),
            Overlay::Parental => owner
                .run(crate::stores::window::WindowSet::lookup)
                .parental()
                .is_some_and(|store| store.is_open()),
            Overlay::CastPairing => crate::root::cast::pairing_open(owner),
            Overlay::DeviceSync => owner
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.device_sync)
                .is_some_and(|store| store.is_open()),
            Overlay::RestoreReview => owner
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.backup)
                .is_some_and(|store| store.is_open()),
            Overlay::Wizard => {
                !crate::root::sports::exploring(owner)
                    && owner
                        .run(WindowSet::lookup)
                        .regular(|main| main.wizard)
                        .is_some_and(|store| store.is_open())
            }
            Overlay::Vod => owner
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.vod)
                .is_some_and(|store| store.is_open()),
            Overlay::Recordings => owner
                .run(WindowSet::lookup)
                .regular(|main| main.recordings)
                .is_some_and(|store| store.is_open()),
            Overlay::GuideRepair => owner
                .run(WindowSet::lookup)
                .regular(|main| main.guide_repair)
                .is_some_and(|store| store.is_open()),
            Overlay::GuideInspection => owner
                .run(WindowSet::lookup)
                .regular(|main| main.guide_inspect)
                .is_some_and(|store| store.is_open()),
            Overlay::GuideSources => owner
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.epg_sources)
                .is_some_and(|store| store.is_open()),
            Overlay::Organization => owner
                .run(WindowSet::lookup)
                .organization()
                .is_some_and(|store| store.is_open()),
            Overlay::CustomGroups => owner
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.custom_groups)
                .is_some_and(|store| store.is_open()),
            Overlay::RemoteEditor => owner
                .run(WindowSet::lookup)
                .regular(|main| main.remote_editor)
                .is_some_and(|store| store.is_open()),
            Overlay::Playlists => owner
                .run(WindowSet::lookup)
                .regular(|main| main.playlists)
                .is_some_and(|store| store.is_open()),
            Overlay::GuideAssign => owner
                .run(WindowSet::lookup)
                .regular(|main| main.guide_assign)
                .is_some_and(|store| store.is_open()),
            Overlay::AppUpdateNotice => crate::root::updates::notice_open(owner),
            Overlay::AppUpdate => crate::root::updates::overlay_open(owner),
            Overlay::Settings => crate::root::settings_screen::is_open(owner),
            Overlay::FavoritesEditor => owner
                .run(WindowSet::lookup)
                .regular(|main| main.favorites_editor)
                .is_some_and(|store| store.is_open()),
            Overlay::Chooser => crate::root::chooser::is_open(owner, false),
            Overlay::Description => crate::root::menu::is_description_open(owner),
            Overlay::PlaylistMenu => crate::root::menu::is_playlist_popup_open(owner),
            Overlay::Menu => {
                crate::root::menu::is_menu_open(owner)
                    && !crate::root::menu::is_playlist_popup_open(owner)
            }
            Overlay::Sports => crate::root::sports::visible(owner),
            Overlay::Search => crate::root::search::is_open(owner),
            Overlay::ChannelPicker => crate::root::multiview::picker_is_open(owner),
            Overlay::ChannelList => crate::root::channels_list::is_open(owner),
        }
    }

    /// Whether a higher UI layer currently covers this one's controls.
    /// This follows the existing paint order only; it changes neither the
    /// input owner nor any screen's state. Screen readers must not activate
    /// controls through a modal backdrop.
    pub(crate) fn accessibility_covered(self, owner: Owner) -> bool {
        Self::ALL
            .into_iter()
            .take_while(|overlay| *overlay != self)
            .any(|overlay| overlay.is_open(owner))
    }

    /// A persistent UI subtree is exposed only while open and unobscured.
    pub(crate) fn accessibility_hidden(self, owner: Owner) -> bool {
        !self.is_open(owner) || self.accessibility_covered(owner)
    }
}

/// The visually highest open overlay owns keys and Back.
pub(crate) fn top_overlay(owner: Owner) -> Option<Overlay> {
    Overlay::top(|overlay| overlay.is_open(owner))
}

/// Whether an overlay that `is` holds for is open.
pub(crate) fn overlay_open(owner: Owner, is: impl Fn(Overlay) -> bool) -> bool {
    Overlay::ALL
        .into_iter()
        .any(|overlay| is(overlay) && overlay.is_open(owner))
}

/// Whether anything at all is open above the guide and the video.
pub(crate) fn any_overlay_open(owner: Owner) -> bool {
    overlay_open(owner, |_| true)
}
