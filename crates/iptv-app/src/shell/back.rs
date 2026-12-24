//! Platform Back handler, top-level exit confirmation, and step-back routing.

use iptv_presentation::play_bar::{BackDestination, back_destination};
use nsh_core::prelude::*;

use crate::ViewMode;
use crate::guide::{Pane, lists};
use crate::kit::{mode, overlay::Overlay};
use crate::playback::{browse_playback, external_player, multiview};
use crate::shell::{desktop, exit_confirmation, input, startup_view};

/// How the host leaves the app after the viewer confirmed it, where it
/// asks first ([`confirm_leaving`]).
static LEAVE: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Makes Back at the top level ask before the app leaves: a Yes/No prompt
/// (No focused; Back closes it), and Yes calls `leave`. For a host whose
/// platform asks for an exit confirmation on Back at the app's first screen;
/// elsewhere the platform's Back leaves at once. Only the first call counts;
/// make it before the app starts.
pub fn confirm_leaving(leave: fn()) {
    let _ = LEAVE.set(leave);
}

/// Whether Back at the top level asks before leaving ([`confirm_leaving`]).
fn asks_before_leaving() -> bool {
    LEAVE.get().is_some()
}

/// Where Back would leave the app: the prompt instead, where the host asks
/// first ([`confirm_leaving`]); `false` (leave) elsewhere.
pub(crate) fn ask_before_leaving(ui: nsh_core::prelude::Owner) -> bool {
    if !asks_before_leaving() {
        return false;
    }
    crate::root::chooser::open(ui, iptv_presentation::chooser::Kind::Leave);
    true
}

/// Yes in the prompt [`confirm_leaving`] asked for: the host leaves.
pub(crate) fn leave() {
    if let Some(leave) = LEAVE.get() {
        leave();
    }
}

struct BackControls {
    panels: bool,
    menu: bool,
}

// The host binding subscribes to both sets of controls. Dispatch reads
// the same facts untracked and still distinguishes menus from panels.
fn back_controls(ui: nsh_core::prelude::Owner) -> BackControls {
    let panels = crate::root::panels::shown(ui) != iptv_presentation::panels::Shown::Hidden
        || crate::root::play_bar::shows(ui);
    let menu = crate::root::menu::is_any_open(ui)
        || crate::root::chooser::is_any_open(ui)
        || ui
            .run(crate::stores::window::WindowSet::lookup)
            .regular(|main| main.favorites_editor)
            .is_some_and(|store| store.is_open());
    BackControls { panels, menu }
}

/// Install the platform Back handler while there is an in-app step to take
/// or an exit confirmation to handle. A pending Long Back release takes
/// precedence over both. The default exit is delegated to the platform,
/// so Android handhelds can preview the gesture back to their launcher.
pub(crate) fn bind_back(ui: nsh_core::prelude::Owner) {
    // The desktop platforms send `on_back_press` only from NSH's own root
    // window, never from a declared one, as the main window is: the app
    // binds their Back keys itself (a player window binds its own Escape,
    // `player_windows.rs`; the mouse's back button is `ready_app`'s). In a
    // text field they stay the platform's: Escape there only leaves it.
    if desktop::DESKTOP {
        let macos = crate::host::MACOS.then_some("cmd+[");
        for key in ["escape", "alt+left"].into_iter().chain(macos) {
            let options = KeyOptions {
                when: nsh_core::keymap::When::NotEditing,
                ..Default::default()
            };
            on_key_with(key, options, move |_| {
                if !input::swallow_back(ui) {
                    go_back(ui);
                }
            });
        }
    } else if crate::host::ANDROID {
        // Hardware keyboards and remotes on Android send KEYCODE_ESCAPE without
        // invoking Android's Back callback, and EditText does not blur on Escape.
        // Route Escape through go_back in both editing and non-editing states so
        // it matches Android Back (leaving a text field first, then stepping back).
        let options = KeyOptions {
            when: nsh_core::keymap::When::Always,
            ..Default::default()
        };
        on_key_with("escape", options, move |_| {
            if !input::swallow_back(ui) {
                go_back(ui);
            }
        });
    }
    let back_target = computed(move || {
        let BackControls { panels, menu } = back_controls(ui);
        let menu = menu
            || crate::root::guide::focus(ui).hint
            || crate::root::channels_list::is_open(ui)
            || crate::root::multiview::picker_is_open(ui);
        (
            crate::root::chrome::mode(ui),
            crate::root::guide::focus_pane(ui),
            panels || menu,
        )
    });
    effect(move || {
        let top = crate::wiring::navigation::top_overlay(ui);
        let rail_root = top.is_none()
            && !input::destination_open(ui)
            && !desktop::fullscreen()
            && match back_target.get() {
                (mode @ (ViewMode::Guide | ViewMode::Overlay), pane, false) => {
                    guide_at_root(ui, mode, pane)
                }
                _ => false,
            };
        // The Sports hub's left panel is the hub's rail: Back from it is the
        // guide rail's.
        let rail_root = rail_root
            || (top == Some(Overlay::Sports)
                && !desktop::fullscreen()
                && crate::root::sports::in_panel(ui));
        let double_back = rail_root
            && exit_confirmation::enabled(ui)
            && lifecycle() == nsh_core::platform::Lifecycle::Active
            && !crate::root::panels::channel_number_active(ui);
        if !double_back {
            crate::root::chrome::apply(
                ui,
                crate::root::chrome::ChromeCommand::SetExitDeadline(None),
            );
        }
        let leaves = match top {
            Some(Overlay::Wizard) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.wizard)
                .is_some_and(|store| store.back_leaves()),
            Some(Overlay::StoreStartupFailure) => startup_view::store_failure_back_leaves(ui),
            _ => rail_root,
        } && !crate::root::panels::channel_number_active(ui)
            && !crate::root::chrome::back_guard_armed_reactive(ui);
        if !leaves || asks_before_leaving() || double_back {
            on_back_press(move || {
                input::swallow_back(ui)
                    || if double_back && leaves {
                        exit_confirmation::press(ui)
                    } else {
                        go_back(ui)
                    }
            });
        }
    });
}

/// One step back (the platform's Back, or a key standing in for it);
/// `false` where Back leaves the app. Where the host asks before leaving
/// ([`confirm_leaving`]), every such last step (the guide's rail, the
/// first run's welcome screen, the store failure screen) opens the prompt
/// instead, over every other layer.
pub(crate) fn go_back(ui: nsh_core::prelude::Owner) -> bool {
    #[cfg(feature = "mixed-screens")]
    if crate::root::player::surface(ui).is_some_and(crate::mixed::dismiss_destination) {
        return true;
    }
    // Back acts on the group the guide's focus is on (`lists::settle`).
    crate::guide::lists::settle(ui);
    // A compact window comes back as it was, the video full screen.
    if crate::playback::pip::exit(ui, iptv_presentation::pip_window::Exit::BackToApp) {
        return true;
    }
    external_player::cancel_pending(ui);
    if crate::root::panels::take_channel_number(
        ui,
        crate::root::panels::ChannelNumberTake::ActiveOnly,
    )
    .is_some()
    {
        return true;
    }
    crate::root::player::command(ui, crate::root::player::PlayerCommand::CancelPendingZap);
    let player = crate::root::player::player(ui);
    let startup = player.cancel_resume();
    browse_playback::activity(ui);
    untracked(|| {
        let top = crate::wiring::navigation::top_overlay(ui);
        let mode = crate::root::chrome::mode(ui);
        let BackControls { panels, menu } = back_controls(ui);
        // Where the video goes back to; the play bar's label names the same.
        let from = crate::root::play_bar::back_from(ui);
        let to = back_destination(from);
        // Direct return belongs only to an unobstructed Guide journey.
        // A passive banner is feedback, not another navigation level.
        #[cfg(feature = "mixed-screens")]
        let direct = mode == ViewMode::Fullscreen
            && !startup
            && !from.tile
            && top.is_none()
            && !menu
            && to == BackDestination::Guide
            && crate::mixed::custom_surface("guide-return-direct");
        #[cfg(not(feature = "mixed-screens"))]
        let direct = false;
        // Explicit controls take one Back. Only a passive tune banner can be
        // dismissed together with playback in a direct-return layout.
        let passive = direct
            && panels
            && crate::root::panels::shown(ui) == iptv_presentation::panels::Shown::Banner
            && !crate::root::play_bar::shows(ui);
        let panels = panels && !passive;
        // A drawer or page is a navigation level even in an OS-fullscreen window.
        // At Home the desktop still gets its usual opportunity to leave fullscreen.
        #[cfg(feature = "mixed-screens")]
        let guide_step = matches!(mode, ViewMode::Guide | ViewMode::Overlay)
            && top.is_none()
            && !panels
            && !menu
            && crate::wiring::navigation::guide_backdrop()
            && shelf_step(ui).is_some_and(|step| step != ShelfStep::Leave);
        #[cfg(not(feature = "mixed-screens"))]
        let guide_step = false;
        match (mode, crate::root::guide::focus_pane(ui), panels || menu) {
            _ if top == Some(Overlay::QuitConfirm) => desktop::quit_confirm::back(ui),
            _ if top == Some(Overlay::Leave) => {
                crate::root::chooser::close(ui);
                true
            }
            _ if top == Some(Overlay::KeepPictureMode) => {
                crate::root::rate_match::back_from_prompt(ui);
                true
            }
            _ if top == Some(Overlay::StoreStartupFailure) => startup_view::store_failure_back(ui),
            _ if top == Some(Overlay::Parental) => {
                if let Some(store) = ui.run(crate::stores::window::WindowSet::lookup).parental() {
                    store.close();
                }
                true
            }
            _ if top == Some(Overlay::CastPairing) => {
                crate::root::cast::close_pairing(ui);
                true
            }
            _ if top == Some(Overlay::DeviceSync) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.device_sync)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::RestoreReview) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.backup)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::AppUpdateNotice) => {
                crate::root::updates::dismiss_notice(ui);
                true
            }
            _ if top == Some(Overlay::AppUpdate) => {
                crate::root::updates::back(ui);
                true
            }
            _ if top == Some(Overlay::Wizard) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.wizard)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::Vod) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.vod)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::Recordings) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.recordings)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::GuideSources) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.epg_sources)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::GuideRepair) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.guide_repair)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::GuideInspection) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.guide_inspect)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::RemoteEditor) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.remote_editor)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::Organization) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .organization()
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::CustomGroups) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.custom_groups)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::Playlists) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.playlists)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::Settings) => {
                crate::shell::app::intercept_unavailable_settings(ui, iptv_nav::Action::Back)
                    || crate::root::settings_screen::back(ui)
            }
            _ if top == Some(Overlay::GuideAssign) => ui
                .run(crate::stores::window::WindowSet::lookup)
                .regular(|main| main.guide_assign)
                .is_some_and(|store| store.back()),
            _ if top == Some(Overlay::FavoritesEditor) => {
                if let Some(store) = ui
                    .run(crate::stores::window::WindowSet::lookup)
                    .regular(|main| main.favorites_editor)
                {
                    store.key(iptv_nav::Action::Back);
                }
                true
            }
            _ if top == Some(Overlay::Chooser) => {
                crate::root::chooser::close(ui);
                true
            }
            _ if matches!(
                top,
                Some(Overlay::Menu | Overlay::PlaylistMenu | Overlay::Description)
            ) =>
            {
                crate::root::menu::back(ui);
                true
            }
            _ if top == Some(Overlay::Sports) => crate::root::sports::back(ui),
            _ if top == Some(Overlay::Search) => {
                crate::root::search::apply(ui, iptv_presentation::search::SearchAction::Back);
                true
            }
            _ if top == Some(Overlay::ChannelList) => {
                crate::root::channels_list::back(ui);
                true
            }
            _ if top == Some(Overlay::ChannelPicker) => {
                crate::root::multiview::picker_key(ui, iptv_nav::Action::Back);
                true
            }
            // The "Is this…?" card over a game hides; its corner tag stays.
            _ if top.is_none() && input::owner(ui) == input::InputOwner::GameCheck => {
                crate::root::sports_watch::hide(ui);
                true
            }
            // The notice before a frame-rate switch is canceled, or a
            // switch made moments ago reverted: the video stays.
            _ if top.is_none()
                && !menu
                && mode == ViewMode::Fullscreen
                && !input::InputOwner::defers_rate_match(ui)
                && crate::root::rate_match::back(ui) =>
            {
                true
            }
            // Keep the window in its current display mode while navigating
            // back into a direct-return guide. Otherwise the operating
            // system's full screen is restored first; the
            // next Back leaves the video for where it was chosen.
            _ if !direct
                && !guide_step
                && crate::root::player::surface(ui) == Some(0)
                && desktop::fullscreen() =>
            {
                desktop::set_fullscreen(false);
                true
            }
            (ViewMode::Fullscreen, _, false) if to == BackDestination::Recordings => {
                crate::root::recordings::open(ui);
                true
            }
            // A movie or an episode: back to its details (#147).
            (ViewMode::Fullscreen, _, false)
                if matches!(to, BackDestination::Movies | BackDestination::Shows)
                    && crate::root::vod::return_from_player(ui) =>
            {
                true
            }
            // A dialog closes, else the active tile goes full screen.
            _ if multiview::is_open(ui) => multiview::back(ui),
            // A tile watched full screen: back to the grid as it was.
            _ if from.tile => multiview::resume(ui),
            (ViewMode::Fullscreen, _, _) if startup && top.is_none() => {
                crate::playback::player_keys::stopped(ui);
                true
            }
            (ViewMode::Fullscreen, _, true) => {
                crate::root::panels::command(ui, crate::root::panels::PanelCommand::Hide);
                crate::root::play_bar::hide(ui);
                true
            }
            (ViewMode::Fullscreen, _, false)
                if to == BackDestination::Sports && crate::root::sports::restore_preview(ui) =>
            {
                true
            }
            (ViewMode::Overlay, _, _) if lists::back_from_game_guide(ui) => true,
            (ViewMode::Guide | ViewMode::Overlay, _, _) => guide_back(ui, mode),
            _ => {
                crate::root::chrome::apply(
                    ui,
                    crate::root::chrome::ChromeCommand::ApplyMode(mode::Action::Back),
                );
                true
            }
        }
    }) || ask_before_leaving(ui)
}

fn guide_at_root(ui: Owner, mode: ViewMode, pane: Pane) -> bool {
    #[cfg(feature = "mixed-screens")]
    if let Some(step) = shelf_step(ui) {
        return step == ShelfStep::Leave
            && !multiview::is_open(ui)
            && !multiview::detour(ui)
            && !crate::playback::pip::in_window(ui);
    }
    pane == Pane::Rail && (mode == ViewMode::Guide || crate::root::player::playing(ui).is_none())
}

fn guide_back(ui: Owner, mode: ViewMode) -> bool {
    #[cfg(feature = "mixed-screens")]
    if let Some(step) = shelf_step(ui) {
        return shelf_back(ui, step);
    }
    if mode == ViewMode::Overlay && crate::root::player::can_return(ui) {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(mode::Action::Back),
        );
        return true;
    }
    lists::back(ui)
}

// The shelf's shortcuts are the rail even though native focus stays in the
// Guide pane. Prediction and dispatch must agree before the platform can leave.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShelfStep {
    /// A guide that moves its own focus gets the key.
    Remote(char),
    /// Its groups lead on to its menu.
    RemoteMenu,
    Groups,
    Now,
    CloseTimeline,
    OpenRail,
    CloseColumns,
    AllChannels,
    Home,
    Shortcuts,
    ClearHint,
    Player,
    Leave,
}

#[cfg(feature = "mixed-screens")]
fn shelf_step(ui: Owner) -> Option<ShelfStep> {
    use crate::stores::guide::Shelf;
    use iptv_presentation::lists::ALL;
    let store = crate::root::guide::store(ui)?;
    let facts = store.facts();
    if let Some(place) = crate::guide::remote::place(store) {
        return Some(remote_back(place));
    }
    if facts.timeline_page && facts.game_guide.is_none() && store.focus_pane() == Pane::Guide {
        return Some(ShelfStep::CloseTimeline);
    }
    if facts.game_guide.is_some() {
        return None;
    }
    // A full desktop guide can cover every native navigation affordance.
    // Back must expose the named destinations even while video is playing.
    // A shelf guide draws those destinations itself, so Back never lays the
    // native rail over it.
    let desktop_guide =
        desktop::DESKTOP && facts.shelf.is_none() && crate::mixed::custom_surface("full-guide");
    if desktop_guide {
        match store.focus_pane() {
            Pane::Rail => return Some(ShelfStep::Leave),
            Pane::Guide => {}
            _ => return Some(ShelfStep::OpenRail),
        }
    } else if facts.shelf.is_none() && !crate::wiring::navigation::guide_backdrop() {
        return None;
    }
    if store.focus_pane() != Pane::Guide {
        return Some(ShelfStep::CloseColumns);
    }
    if store.list_len() == 0 {
        if store.list_entry() != ALL && (store.hooks().visible_entries)().position(ALL).is_some() {
            return Some(ShelfStep::AllChannels);
        }
    } else if let Some(page) = facts.shelf {
        match page {
            Shelf::Timeline => return Some(ShelfStep::Home),
            Shelf::Home => return Some(ShelfStep::Shortcuts),
            Shelf::Destination(_) | Shelf::List(_) | Shelf::AddPlaylist => {}
        }
    }
    // An empty list with no All shortcut is already at the root.
    Some(if store.focus().hint {
        ShelfStep::ClearHint
    } else if desktop_guide {
        ShelfStep::OpenRail
    } else if crate::root::player::can_return(ui) {
        ShelfStep::Player
    } else {
        ShelfStep::Leave
    })
}

/// Back in a guide that moves its own focus: to now, the groups, the guide's
/// menu, and out. On its home the groups are a button's, so they close onto it.
#[cfg(feature = "mixed-screens")]
fn remote_back(place: crate::guide::remote::Place) -> ShelfStep {
    match place.pane {
        Pane::Guide if place.own() && place.root => ShelfStep::Leave,
        Pane::Guide if place.own() => ShelfStep::Remote('b'),
        Pane::Guide if !place.live => ShelfStep::Now,
        Pane::Guide => ShelfStep::Groups,
        Pane::Groups if !place.home => ShelfStep::RemoteMenu,
        _ => ShelfStep::CloseColumns,
    }
}

#[cfg(feature = "mixed-screens")]
fn shelf_back(ui: Owner, step: ShelfStep) -> bool {
    use crate::stores::guide::{FullStep, GuideCommand, Shelf};
    use iptv_presentation::{browse::RailItem, lists::ALL};
    let Some(store) = crate::root::guide::store(ui) else {
        return false;
    };
    match step {
        ShelfStep::Remote(key) => {
            store.command(GuideCommand::Full(FullStep::Key(key)));
        }
        ShelfStep::RemoteMenu => {
            store.command(GuideCommand::CloseColumns { clear_hint: true });
            store.command(GuideCommand::Full(FullStep::Key('g')));
        }
        ShelfStep::Groups => lists::open_groups(ui),
        ShelfStep::Now => store.command(GuideCommand::JumpToNow),
        ShelfStep::CloseTimeline => {
            store.command(GuideCommand::Full(FullStep::Timeline(false)));
            store.command(GuideCommand::JumpToNow);
        }
        ShelfStep::OpenRail => lists::open_rail(ui, Some(RailItem::Tv)),
        ShelfStep::CloseColumns => store.command(GuideCommand::CloseColumns { clear_hint: true }),
        ShelfStep::AllChannels => {
            (store.hooks().activate_entry)(ALL);
            store.command(GuideCommand::CloseColumns { clear_hint: true });
            if store.facts().shelf.is_some() {
                store.command(GuideCommand::Shelf(Some(Shelf::Home)));
            }
        }
        ShelfStep::Home => {
            store.command(GuideCommand::Shelf(Some(Shelf::Home)));
            store.command(GuideCommand::JumpToNow);
        }
        ShelfStep::Shortcuts => {
            store.command(GuideCommand::Shelf(Some(Shelf::Destination(RailItem::Tv))))
        }
        ShelfStep::ClearHint => store.command(GuideCommand::ClearHint),
        ShelfStep::Player => crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(mode::Action::ReturnToPlayer),
        ),
        // Hand off once to go_back's existing confirmation / platform path.
        ShelfStep::Leave => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::fakes::playback_controllers_tests::with_fixture;
    use crate::stores::window::FixtureStores;
    use iptv_presentation::menu::Origin;

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn shelf_back_reaches_shortcuts_then_returns_to_video_or_yields_to_the_host() {
        use crate::stores::guide::{GuideCommand, Shelf};
        use iptv_presentation::{
            browse::RailItem,
            guide::Focus,
            lists::{ALL, ChannelList, Opening},
        };
        with_fixture(|fx| {
            let ui = fx.owner;
            let store = fx.guide;
            let mut focus = Focus::at(120);
            focus.cursor = 150;
            focus.pane = Pane::Rail;
            store.command(GuideCommand::RestoreCatalog {
                list: std::rc::Rc::new(ChannelList::new(ALL, vec![0])),
                focus,
                default_row: false,
                opening: Opening::Settled,
            });
            store.command(GuideCommand::Shelf(Some(Shelf::Timeline)));
            let leaves = ui.run(move || {
                computed(move || guide_at_root(ui, ViewMode::Guide, store.focus_pane()))
            });

            // Each press takes exactly one step, even with the rail open.
            assert!(!leaves.get());
            assert!(guide_back(ui, ViewMode::Guide));
            assert_eq!(store.focus_pane(), Pane::Guide);
            assert!(store.facts().shelf == Some(Shelf::Timeline));
            assert_eq!(store.focus().cursor, 150);
            assert!(!leaves.get());
            assert!(guide_back(ui, ViewMode::Guide));
            assert!(store.facts().shelf == Some(Shelf::Home));
            assert_eq!(store.focus().cursor, 120);
            assert!(!leaves.get());
            assert!(guide_back(ui, ViewMode::Guide));
            assert!(store.facts().shelf == Some(Shelf::Destination(RailItem::Tv)));

            // No wrap to Home, no native Groups step and no second dispatch.
            for shortcut in [
                Shelf::Destination(RailItem::Tv),
                Shelf::Destination(RailItem::Search),
                Shelf::List(ALL),
                Shelf::AddPlaylist,
            ] {
                store.command(GuideCommand::Shelf(Some(shortcut)));
                assert!(leaves.get());
                assert!(!guide_back(ui, ViewMode::Guide));
                assert!(store.facts().shelf == Some(shortcut));
                assert_eq!(store.focus_pane(), Pane::Guide);
            }
            fx.player.stream(0).play.set_row(Some(0));
            assert!(!leaves.get());
            assert!(!guide_at_root(ui, ViewMode::Overlay, Pane::Guide));
            assert!(guide_back(ui, ViewMode::Guide));
            assert_eq!(crate::root::chrome::mode(ui), ViewMode::Fullscreen);
            fx.dispose();
        });
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn back_from_a_guides_programmes_goes_to_now_the_groups_the_menu_and_out() {
        use crate::guide::remote::Place as RemotePlace;
        let rows = RemotePlace {
            pane: Pane::Guide,
            home: false,
            active: false,
            root: false,
            live: false,
            edge: false,
        };
        let live = RemotePlace { live: true, ..rows };
        let groups = RemotePlace {
            pane: Pane::Groups,
            ..live
        };
        let beside = RemotePlace {
            active: true,
            ..live
        };
        let outermost = RemotePlace {
            root: true,
            ..beside
        };
        let home = RemotePlace { home: true, ..live };
        for (place, step) in [
            (rows, ShelfStep::Now),
            (live, ShelfStep::Groups),
            (groups, ShelfStep::RemoteMenu),
            (beside, ShelfStep::Remote('b')),
            (outermost, ShelfStep::Leave),
            (home, ShelfStep::Remote('b')),
            (RemotePlace { root: true, ..home }, ShelfStep::Leave),
            (
                RemotePlace {
                    pane: Pane::Groups,
                    ..home
                },
                ShelfStep::CloseColumns,
            ),
        ] {
            assert!(remote_back(place) == step, "{place:?}");
        }
    }

    #[test]
    fn back_controls_tracks_description_and_handles_missing_and_disposed_owners() {
        with_fixture(|fx| {
            let (empty, ()) = nsh_core::element::create_root(|| {
                FixtureStores::default().provide();
            });
            let empty_controls = back_controls(empty);
            assert!(!empty_controls.panels && !empty_controls.menu);
            empty.dispose();

            let owner = fx.owner;
            let menu_open = owner.run(move || computed(move || back_controls(owner).menu));
            assert!(!menu_open.get());

            let origin = Origin {
                channel: 0,
                program_start: 0,
            };
            crate::root::menu::open_description(owner, origin);
            assert!(menu_open.get());
            assert!(untracked(|| back_controls(owner).menu));

            crate::root::menu::close_description(owner);
            assert!(!menu_open.get());

            // Negative control: closing an already-closed description is an
            // untracked no-op and does not notify reactive readers.
            let desc_runs = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let desc_in_effect = std::rc::Rc::clone(&desc_runs);
            owner.run(move || {
                effect(move || {
                    let _ = crate::root::menu::is_description_open(owner);
                    desc_in_effect.set(desc_in_effect.get() + 1);
                });
            });
            assert_eq!(desc_runs.get(), 1);
            crate::root::menu::close_description(owner);
            assert_eq!(desc_runs.get(), 1);

            crate::root::menu::open_description(owner, origin);
            assert!(menu_open.get());
            fx.dispose();
            assert!(!back_controls(owner).menu);
        });
    }
}
