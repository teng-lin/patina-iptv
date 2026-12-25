//! Actions for the guide after playback and overlays have had their turn.
use nsh_core::prelude::Owner;

use super::{Action, Move, Pane, RemoteKey, ViewMode};
#[cfg(feature = "mixed-screens")]
use crate::stores::guide::Shelf;
#[cfg(feature = "mixed-screens")]
use iptv_presentation::{
    browse::{RailItem, SectionMenu},
    lists::{ALL, FAVORITES, VisibleEntries},
};

pub(super) fn apply(ui: Owner, key: RemoteKey, action: Action) {
    #[cfg(feature = "mixed-screens")]
    if shelf_action(ui, action) {
        return;
    }
    let mv = |m: Move| crate::guide::lists::navigate(ui, m);
    match action {
        Action::Record => record(ui),
        Action::ShowMenu if crate::root::guide::focus_pane(ui) == Pane::Groups => {
            let entry = crate::root::guide::focus_untracked(ui).group;
            let combined =
                crate::wiring::data::combined::active(&crate::wiring::runtime_owner::runtime());
            if ((key == RemoteKey::Menu && !combined && entry == iptv_presentation::lists::ALL)
                || (!crate::root::menu::open_group_options(ui, entry)
                    && crate::root::shared::library_shown_untracked(ui).is_none()
                    && !combined))
                && let Some(store) = ui
                    .run(crate::stores::window::WindowSet::lookup)
                    .regular(|main| main.wizard)
            {
                store.open_add();
            }
        }
        Action::ShowMenu if crate::root::guide::focus_pane(ui) == Pane::Rail => {}
        Action::ShowMenu
            if crate::root::chrome::mode(ui) != ViewMode::Fullscreen
                && crate::root::guide::focus_pane(ui) == Pane::Guide =>
        {
            crate::root::menu::open_timeline_context(ui);
        }
        Action::ShowMenu => crate::root::menu::open(ui),
        Action::MoveUp => mv(Move::Up),
        Action::MoveDown => mv(Move::Down),
        // The backdrop group picker is a modal drawer. Left dismisses it like
        // Back where Patina's rail would open. A design's own menu gets the keys.
        #[cfg(feature = "mixed-screens")]
        Action::MoveLeft
            if crate::wiring::navigation::section_menu() == SectionMenu::Patina
                && crate::root::guide::focus_pane(ui) == Pane::Groups
                && crate::root::chrome::mode(ui) != ViewMode::Fullscreen
                && crate::root::player::surface(ui)
                    .is_some_and(crate::mixed::group_browser::installed) =>
        {
            crate::root::guide::command(
                ui,
                crate::stores::guide::GuideCommand::CloseColumns { clear_hint: true },
            );
        }
        Action::MoveLeft => mv(Move::Left),
        Action::MoveRight => mv(Move::Right),
        Action::Select => {
            if !matches!(
                crate::root::guide::focus_pane(ui),
                Pane::Guide | Pane::Groups
            ) || !(crate::guide::missing_favorites::open_from_empty(ui)
                || crate::root::menu::open_empty_group_settings(ui))
            {
                crate::guide::lists::ok(ui);
            }
        }
        Action::ShowGuide => crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ShowGuide),
        ),
        Action::ShowGroups => crate::guide::lists::open_groups(ui),
        Action::OpenSearch => crate::root::search::open(ui),
        a @ (Action::JumpToNow
        | Action::HourBack
        | Action::HourForward
        | Action::DayBack
        | Action::DayForward
        | Action::ToggleGroups) => {
            if let Some(store) = ui.run(crate::stores::window::WindowSet::lookup).guide() {
                crate::guide::grid::keys::apply(store, a);
            }
        }
        Action::ReturnToPlayer if crate::root::player::can_return(ui) => {
            crate::root::chrome::apply(
                ui,
                crate::root::chrome::ChromeCommand::ApplyMode(
                    crate::kit::mode::Action::ReturnToPlayer,
                ),
            );
        }
        Action::ToggleFavorite => {
            if let Some(channel) = if crate::root::chrome::mode(ui) == ViewMode::Fullscreen {
                crate::root::player::playing(ui)
            } else {
                crate::guide::lists::focused_channel(ui)
            } {
                crate::guide::favorites::toggle(ui, channel);
            }
        }
        Action::PageUp => page(ui, -1),
        Action::PageDown => page(ui, 1),
        other => log::info!("iptv action {other:?} not implemented yet"),
    }
}

/// Page up/down: moves the focus by the rows on screen.
fn page(ui: Owner, dir: isize) {
    let rows = crate::root::guide::visible_rows(ui).map_or(8, |(a, b)| (b - a).max(1));
    crate::root::guide::command(
        ui,
        crate::root::guide::GuideCommand::Page {
            delta: dir * rows as isize,
        },
    );
}

/// Capture the focused airing before handing off to Recordings. All later
/// checks use the source incarnation, channel key and original UTC window.
fn record(ui: Owner) {
    let Some(channel) = crate::guide::lists::focused_channel(ui) else {
        crate::root::recordings::current(ui, None);
        return;
    };
    let minute = crate::root::guide::focus_untracked(ui).cursor;
    let schedule = crate::wiring::runtime_owner::runtime().schedule();
    let target = iptv_guide::combined::recording_target(
        &*schedule,
        channel,
        minute,
        crate::kit::i18n::tr("No information"),
    );
    let Some(target) = target else {
        crate::kit::toast::notify(crate::kit::i18n::tr("Choose an available channel"));
        return;
    };
    #[cfg(feature = "test-support")]
    if let Some(release) = crate::test_support::record_delivery::capture(&target.original.channel) {
        nsh_core::prelude::spawn(async move {
            if release.await.is_ok() && ui.is_live() {
                crate::root::recordings::current(ui, Some(target));
            }
        });
        return;
    }
    crate::root::recordings::current(ui, Some(target));
}

#[cfg(feature = "mixed-screens")]
fn shelf_action(ui: Owner, action: Action) -> bool {
    let Some(store) = crate::root::guide::store(ui) else {
        return false;
    };
    let Some(page) = store.facts().shelf else {
        return false;
    };
    if page == Shelf::Timeline
        || store.focus_pane() != Pane::Guide
        || store.list_len() == 0
        || store.facts().game_guide.is_some()
        || crate::root::chrome::mode(ui) == ViewMode::Fullscreen
    {
        return false;
    }
    let hooks = store.hooks();
    let set = |next| store.command(crate::stores::guide::GuideCommand::Shelf(Some(next)));
    if page == Shelf::Home {
        match action {
            Action::MoveLeft if store.focus_untracked().channel == 0 => {
                set(Shelf::Destination(RailItem::Tv))
            }
            // The menu from any card. The channels move with Left and Right.
            Action::MoveUp => set(Shelf::Destination(RailItem::Tv)),
            Action::MoveLeft => crate::guide::lists::navigate(ui, Move::Up),
            Action::MoveRight => crate::guide::lists::navigate(ui, Move::Down),
            Action::ShowGuide => set(Shelf::Timeline),
            _ => return false,
        }
        return true;
    }
    let items = (hooks.rail_items)();
    let mut choices: Vec<_> = items.iter().copied().map(Shelf::Destination).collect();
    // A menu across the top holds the sections alone, side by side.
    let across = crate::wiring::navigation::section_menu() == SectionMenu::Top;
    if !across
        && !items.is_empty()
        && let Some(entry) = list_shortcut(store.list_entry(), (hooks.visible_entries)())
    {
        choices.insert(1, Shelf::List(entry));
    }
    // With channels the page draws no such button. Without any it is the main one.
    if hooks.add_playlist.is_some() && nsh_core::prelude::untracked(|| store.list_len()) == 0 {
        choices.push(Shelf::AddPlaylist);
    }
    let step = if across {
        menu_step(page, action, &choices)
    } else {
        shortcut_step(page, action, &choices)
    };
    match step {
        Shortcut::Pass => return false,
        Shortcut::Consume => {}
        Shortcut::Focus(next) => set(next),
        Shortcut::Activate => match page {
            Shelf::Destination(RailItem::Tv) => set(Shelf::Timeline),
            Shelf::Destination(item) => {
                if let Some(index) = items.iter().position(|v| *v == item) {
                    (hooks.tap_rail)(index);
                }
            }
            Shelf::AddPlaylist => {
                if let Some(add) = &hooks.add_playlist {
                    add();
                }
            }
            Shelf::List(id) => {
                set(Shelf::Home);
                (hooks.activate_entry)(id);
                store
                    .command(crate::stores::guide::GuideCommand::CloseColumns { clear_hint: true });
            }
            _ => return false,
        },
    }
    true
}

#[cfg(feature = "mixed-screens")]
fn list_shortcut(current: usize, visible: VisibleEntries) -> Option<usize> {
    // The single list slot offers Favorites first, then All if actionable.
    [FAVORITES, ALL]
        .into_iter()
        .find(|&id| id != current && visible.position(id).is_some())
}

#[cfg(feature = "mixed-screens")]
enum Shortcut {
    Pass,
    Consume,
    Focus(Shelf),
    Activate,
}

#[cfg(feature = "mixed-screens")]
fn shortcut_step(page: Shelf, action: Action, choices: &[Shelf]) -> Shortcut {
    // Route resolved actions, including long presses and remapped keys.
    // A shortcut owns no channel. Leave host shortcuts alone even if the
    // selected destination disappeared during a catalog refresh.
    let at = choices.iter().position(|v| *v == page);
    match (action, at) {
        (Action::ShowMenu | Action::Record | Action::ToggleFavorite, _) => Shortcut::Consume,
        (Action::MoveRight, _) | (Action::MoveUp, Some(0)) | (Action::Select, None) => {
            Shortcut::Focus(Shelf::Home)
        }
        // Re-enter the visible choices on an arrow. Never activate a
        // replacement on the OK press intended for a vanished shortcut.
        (Action::MoveUp | Action::MoveDown | Action::MoveLeft, None) => {
            Shortcut::Focus(choices.first().copied().unwrap_or(Shelf::Home))
        }
        (Action::MoveLeft, Some(_)) => Shortcut::Consume,
        (Action::MoveUp, Some(i)) => Shortcut::Focus(choices[i - 1]),
        (Action::MoveDown, Some(i)) => Shortcut::Focus(choices.get(i + 1).copied().unwrap_or(page)),
        (Action::Select, Some(_)) => Shortcut::Activate,
        _ => Shortcut::Pass,
    }
}

/// The same choices in a row above the channels: Left and Right step through
/// them, and Down returns to the channels.
#[cfg(feature = "mixed-screens")]
fn menu_step(page: Shelf, action: Action, choices: &[Shelf]) -> Shortcut {
    let turned = match action {
        Action::MoveLeft if choices.first() == Some(&page) => return Shortcut::Consume,
        Action::MoveLeft => Action::MoveUp,
        Action::MoveRight => Action::MoveDown,
        Action::MoveUp => Action::MoveLeft,
        Action::MoveDown => Action::MoveRight,
        other => other,
    };
    shortcut_step(page, turned, choices)
}

#[cfg(all(test, feature = "mixed-screens"))]
mod tests {
    use super::*;
    use iptv_nav::{Binding, Context, Keymap, Press};
    use iptv_presentation::lists::FIRST_GROUP;

    #[test]
    fn shortcuts_consume_channel_actions_after_key_mapping_only() {
        let mut map = Keymap::defaults();
        map.set_override(Binding {
            context: Some(Context::Guide),
            key: RemoteKey::Info,
            press: Press::Short,
            action: Action::ShowMenu,
        });
        let menu = map
            .resolve(Context::Guide, RemoteKey::Info, Press::Short)
            .unwrap();
        let choices = [
            Shelf::Destination(RailItem::Tv),
            Shelf::List(ALL),
            Shelf::AddPlaylist,
        ];
        for page in choices {
            for action in [menu, Action::Record, Action::ToggleFavorite] {
                assert!(matches!(
                    shortcut_step(page, action, &choices),
                    Shortcut::Consume
                ));
            }
            for action in [
                Action::OpenSearch,
                Action::ShowGroups,
                Action::ReturnToPlayer,
                Action::PageDown,
            ] {
                assert!(matches!(
                    shortcut_step(page, action, &choices),
                    Shortcut::Pass
                ));
            }
            assert!(matches!(
                shortcut_step(page, Action::Select, &choices),
                Shortcut::Activate
            ));
        }
    }

    #[test]
    fn a_menu_across_the_top_steps_sideways_and_down_leaves_it() {
        let choices = [
            Shelf::Destination(RailItem::Search),
            Shelf::Destination(RailItem::Tv),
        ];
        let [first, last] = choices;
        for (page, action, want) in [
            (first, Action::MoveRight, last),
            (last, Action::MoveRight, last),
            (last, Action::MoveLeft, first),
            (first, Action::MoveDown, Shelf::Home),
            (last, Action::MoveDown, Shelf::Home),
        ] {
            assert!(
                matches!(menu_step(page, action, &choices), Shortcut::Focus(next) if next == want)
            );
        }
        for (page, action) in [
            (first, Action::MoveLeft),
            (first, Action::MoveUp),
            (last, Action::MoveUp),
        ] {
            assert!(matches!(
                menu_step(page, action, &choices),
                Shortcut::Consume
            ));
        }
        assert!(matches!(
            menu_step(last, Action::Select, &choices),
            Shortcut::Activate
        ));
    }

    #[test]
    fn list_shortcut_prefers_visible_non_current_favorites_then_all() {
        let both = VisibleEntries::all(FIRST_GROUP + 1);
        let just_all = VisibleEntries::new(FIRST_GROUP + 1, [false, false, true]);
        assert_eq!(list_shortcut(FIRST_GROUP, both), Some(FAVORITES));
        assert_eq!(list_shortcut(FAVORITES, both), Some(ALL));
        assert_eq!(list_shortcut(FIRST_GROUP, just_all), Some(ALL));
        assert_eq!(list_shortcut(ALL, just_all), None);
        assert_eq!(
            list_shortcut(
                FIRST_GROUP,
                VisibleEntries::new(FIRST_GROUP + 1, [false; FIRST_GROUP])
            ),
            None
        );
    }

    #[test]
    fn stale_shortcut_does_not_activate_its_replacement_or_eat_search() {
        let stale = Shelf::List(FAVORITES);
        let choices = [Shelf::Destination(RailItem::Search), Shelf::List(ALL)];
        assert!(matches!(
            shortcut_step(stale, Action::Select, &choices),
            Shortcut::Focus(Shelf::Home)
        ));
        assert!(matches!(
            shortcut_step(stale, Action::OpenSearch, &choices),
            Shortcut::Pass
        ));
        assert!(matches!(
            shortcut_step(stale, Action::MoveDown, &choices),
            Shortcut::Focus(Shelf::Destination(RailItem::Search))
        ));
        assert!(matches!(
            shortcut_step(choices[0], Action::MoveDown, &choices),
            Shortcut::Focus(Shelf::List(ALL))
        ));
    }
}
