//! Actions consumed by the visible modal or overlay.
use super::Action;
use crate::shell::overlays::Overlay;

pub(super) fn apply(ui: nsh_core::prelude::Owner, action: Action) -> bool {
    let top = crate::wiring::navigation::top_overlay(ui);
    match top {
        Some(Overlay::QuitConfirm) => crate::shell::desktop::quit_confirm::key(ui, action),
        Some(Overlay::StoreStartupFailure) => {
            crate::shell::startup_view::store_failure_key(ui, action)
        }
        Some(Overlay::KeepPictureMode) => crate::root::rate_match::key(ui, action),
        Some(Overlay::Vod) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).vod {
                store.key(action);
            }
        }
        Some(Overlay::Parental) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).parental {
                store.key(action);
            }
        }
        Some(Overlay::CastPairing) => crate::root::cast::pairing_key(ui, action),
        Some(Overlay::RestoreReview) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).backup {
                store.key(action);
            }
        }
        Some(Overlay::Recordings) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).recordings {
                store.key(action);
            }
        }
        Some(Overlay::Wizard) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).wizard {
                store.key(action);
            }
        }
        Some(Overlay::GuideRepair) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).guide_repair {
                store.key(action);
            }
        }
        Some(Overlay::GuideInspection) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).guide_inspect {
                store.key(action);
            }
        }
        Some(Overlay::GuideSources) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).epg_sources {
                store.key(action);
            }
        }
        Some(Overlay::RemoteEditor) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).remote_editor {
                store.key(action);
            }
        }
        Some(Overlay::Organization) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).organization {
                store.key(action);
            }
        }
        Some(Overlay::CustomGroups) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).custom_groups {
                store.key(action);
            }
        }
        Some(Overlay::Playlists) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).playlists {
                store.key(action);
            }
        }
        Some(Overlay::AppUpdateNotice) => crate::root::updates::notice_key(ui, action),
        Some(Overlay::AppUpdate) => crate::root::updates::key(ui, action),
        Some(Overlay::Settings) => crate::root::settings_screen::key(ui, action),
        Some(Overlay::GuideAssign) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).guide_assign {
                store.key(action);
            }
        }
        Some(Overlay::FavoritesEditor) => {
            if let Some(store) = crate::stores::window::WindowStores::of(ui).favorites_editor {
                store.key(action);
            }
        }
        Some(Overlay::ChannelPicker) => crate::playback::multiview_picker::key(ui, action),
        Some(Overlay::ChannelList) => crate::root::channels_list::key(ui, action),
        Some(Overlay::Search) => crate::root::search::key(ui, action),
        Some(Overlay::Chooser | Overlay::Leave) => chooser(ui, action, top == Some(Overlay::Leave)),
        Some(Overlay::Description) => description(ui, action),
        Some(Overlay::Menu | Overlay::PlaylistMenu) => menu(ui, action),
        None => return false,
    }
    true
}

fn chooser(ui: nsh_core::prelude::Owner, action: Action, leave: bool) {
    let Some(store) = crate::stores::window::WindowStores::of(ui).chooser else {
        return;
    };
    match action {
        Action::MoveUp => store.move_focus(-1),
        Action::MoveDown => store.move_focus(1),
        Action::MoveLeft if leave => store.focus_leave(false),
        Action::MoveRight if leave => store.focus_leave(true),
        Action::Select => store.pick_focused(),
        Action::Back | Action::ShowMenu => store.close(),
        _ => {}
    }
}

fn description(ui: nsh_core::prelude::Owner, action: Action) {
    crate::root::menu::key_description(ui, action);
}

fn menu(ui: nsh_core::prelude::Owner, action: Action) {
    crate::root::menu::key_menu(ui, action);
}
