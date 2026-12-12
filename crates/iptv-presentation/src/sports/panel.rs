//! What a Sports panel on the shared context menu is about.

use iptv_core::sports::{EventKey, LeagueKey, TeamKey};

use super::GroupKey;
use crate::menu::Row;

/// The subject of a Sports panel. The Sports hub supplies its rows; the
/// context menu shows them like any other menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Panel {
    /// A game, with the team row it was opened from, if any.
    Game {
        event: EventKey,
        team: Option<TeamKey>,
    },
    /// A team without a game this week.
    Bye(TeamKey),
    /// The question before removing a team or a league from Favorites.
    Unfollow(Follow),
    /// A group's options in the groups column.
    Group(GroupKey),
    /// A team's options, opened from its row or from a game.
    Team {
        team: TeamKey,
        game: Option<EventKey>,
    },
    /// The hidden leagues and teams, to show again.
    Hidden,
}

/// A Favorites entry: a team or a league.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Follow {
    Team(TeamKey),
    League(LeagueKey),
}

/// How sure the app is that a channel shows a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTag {
    /// The guide's listing is confirmed to be this game.
    Verified,
    /// The channel might be showing it.
    NotVerified,
    /// The viewer said it is, on this TV ("Yes, keep watching").
    Confirmed,
}

/// One row's text in a panel another feature supplies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelLine {
    /// The row's main text.
    pub title: String,
    /// A second line, or empty.
    pub subtitle: String,
    /// Short text in a well before the title: a channel number, initials.
    pub well: Option<String>,
    /// How sure the channel row is.
    pub tag: Option<PanelTag>,
    /// What OK does on this row. Rows without one use the panel's own.
    pub hint: Option<String>,
    /// Whether the title may take more than one line.
    pub wraps: bool,
}

/// The rows of a Sports panel, which the Sports hub supplies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelRows {
    /// The small line above the title: league and status.
    pub kicker: String,
    /// The panel's title.
    pub title: String,
    /// A revealed score that stays visible while the rows scroll.
    pub score: Option<String>,
    /// The rows in order, each with its text.
    pub rows: Vec<(Row, PanelLine)>,
}

/// What a Sports panel does after one of its rows is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelOutcome {
    /// The choice is done: the menu closes.
    Close,
    /// The panel stays open with its rows brought up to date.
    Stay,
    /// Another panel opens; Back returns to this one.
    Open(Panel),
    /// Returns to the panel this one was opened from.
    Back,
}
