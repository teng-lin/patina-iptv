//! Actions for the guide after playback and overlays have had their turn.
use super::{Action, Move, Pane, RemoteKey, Ui, ViewMode};

pub(super) fn apply(ui: Ui, key: RemoteKey, action: Action) {
    let mv = |m: Move| crate::guide::lists::navigate(ui, m);
    match action {
        Action::Record => crate::root::recordings::current(ui.owner),
        Action::ShowMenu if crate::root::guide::focus_pane(ui.owner) == Pane::Groups => {
            let entry = crate::root::guide::focus_untracked(ui.owner).group;
            let combined =
                crate::wiring::data::combined::active(&crate::wiring::runtime_owner::runtime());
            if ((key == RemoteKey::Menu && !combined && entry == iptv_presentation::lists::ALL)
                || (!crate::root::menu::open_group_options(ui.owner, entry)
                    && crate::root::shared::library_shown_untracked(ui.owner).is_none()
                    && !combined))
                && let Some(store) = crate::stores::window::WindowStores::of(ui.owner).wizard
            {
                store.open_add();
            }
        }
        Action::ShowMenu if crate::root::guide::focus_pane(ui.owner) == Pane::Rail => {}
        Action::ShowMenu
            if crate::root::chrome::mode(ui.owner) != ViewMode::Fullscreen
                && crate::root::guide::focus_pane(ui.owner) == Pane::Guide =>
        {
            crate::root::menu::open_timeline_context(ui.owner);
        }
        Action::ShowMenu => crate::root::menu::open(ui.owner),
        Action::MoveUp => mv(Move::Up),
        Action::MoveDown => mv(Move::Down),
        Action::MoveLeft => mv(Move::Left),
        Action::MoveRight => mv(Move::Right),
        Action::Select => {
            if !matches!(
                crate::root::guide::focus_pane(ui.owner),
                Pane::Guide | Pane::Groups
            ) || !(crate::guide::missing_favorites::open_from_empty(ui.owner)
                || crate::root::menu::open_empty_group_settings(ui.owner))
            {
                crate::guide::lists::ok(ui);
            }
        }
        Action::ShowGuide => crate::root::chrome::apply(ui.owner, crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ShowGuide)),
        Action::ShowGroups => crate::guide::lists::open_groups(ui.owner),
        Action::OpenSearch => crate::root::search::open(ui.owner),
        a @ (Action::JumpToNow
        | Action::HourBack
        | Action::HourForward
        | Action::DayBack
        | Action::DayForward
        | Action::ToggleGroups) => crate::guide::grid::keys::apply(ui.owner, a),
        Action::ReturnToPlayer if crate::root::player::playing(ui.owner).is_some() => {
            crate::root::chrome::apply(ui.owner, crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToPlayer));
        }
        Action::ToggleFavorite => {
            if let Some(channel) = if crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen {
                crate::root::player::playing(ui.owner)
            } else {
                crate::guide::lists::focused_channel(ui.owner)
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
fn page(ui: Ui, dir: isize) {
    let rows = crate::root::guide::visible_rows(ui.owner).map_or(8, |(a, b)| (b - a).max(1));
    crate::root::guide::command(
        ui.owner,
        crate::root::guide::GuideCommand::Page {
            delta: dir * rows as isize,
        },
    );
}
