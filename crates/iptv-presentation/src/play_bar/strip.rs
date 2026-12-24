//! The recently watched strip (#770): on a TV, a long press of OK over
//! full-screen live video shows it where the play bar shows. In order:
//! TV Guide, the live channels watched before this one (newest first),
//! then Clear, which empties that list. While a game is live (Sports),
//! a live games section comes first: the Sports hub, then the games the
//! viewer can watch. The play bar's Live games opens the same strip.
//!
//! The runtime owns the list (`iptv_core::favorites::Recent`: live
//! channels only, newest first, kept across restarts). The strip shows the
//! first [`LIMIT`] of them that are not on screen now. The remote moves
//! along it by item, a channel by its key ([`Strip`]), so a list that
//! changes under the focus (a channel started playing and left it) keeps
//! the focus on a channel rather than on a place.

/// The most channels the strip shows.
pub const LIMIT: usize = 15;

/// The strip's channels: `recent` (newest first) without `current`, the
/// channel on screen, at most [`LIMIT`] of them.
pub fn channels(recent: &[usize], current: Option<usize>) -> Vec<usize> {
    recent
        .iter()
        .copied()
        .filter(|&channel| Some(channel) != current)
        .take(LIMIT)
        .collect()
}

/// An item of the strip; a channel by its key, a game by its event key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Item {
    /// The Sports hub (first while the live games section shows).
    Hub,
    /// A live game (Sports), by its event key.
    Game(String),
    /// The guide over the video.
    #[default]
    Guide,
    Channel(String),
    /// Empties the recently watched list.
    Clear,
}

/// What OK on the strip does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The Sports hub.
    Hub,
    /// The game at this place among the strip's games.
    Game(usize),
    Guide,
    /// The channel at this place among the strip's channels.
    Channel(usize),
    Clear,
}

/// The strip's games and channels by key, in order, and whether Clear has
/// a list to empty.
///
/// While a game is live (Sports), a live games section comes first: the
/// Sports hub, then the games ([`Row::with_games`]). TV Guide, the
/// channels and Clear follow, as without it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub keys: Vec<String>,
    /// The live games section's games, by event key, in order.
    pub games: Vec<String>,
    /// The game playing now, if it is among `games`: the strip opens on
    /// the first game that is not this one.
    pub playing: Option<String>,
    /// Whether the live games section shows (the Sports hub first).
    pub hub: bool,
    clearable: bool,
}

impl Row {
    /// `keys`, the channels shown; `history`: the list Clear empties holds
    /// channels, also ones the strip leaves out (the one playing, blocked
    /// ones).
    pub fn new(keys: Vec<String>, history: bool) -> Self {
        Row {
            clearable: history || !keys.is_empty(),
            keys,
            ..Row::default()
        }
    }

    /// The row with its live games section first: the Sports hub, then
    /// `games`, `playing` among them marked as the one on screen.
    pub fn with_games(mut self, games: Vec<String>, playing: Option<String>) -> Self {
        self.hub = true;
        self.playing = playing.filter(|key| games.contains(key));
        self.games = games;
        self
    }

    /// TV Guide's place: after the live games section, when it shows.
    pub fn guide_at(&self) -> usize {
        if self.hub { 1 + self.games.len() } else { 0 }
    }
}

/// Whether Clear can act: only while there is history to clear, shown or
/// not.
pub fn clear_enabled(row: &Row) -> bool {
    row.clearable
}

/// The item at `at`, a place in `row`: the Sports hub and the games when
/// they show, then TV Guide, the channels, Clear last.
fn item_at(at: usize, row: &Row) -> Item {
    let guide = row.guide_at();
    match at {
        0 if row.hub => Item::Hub,
        at if at < guide => Item::Game(row.games[at - 1].clone()),
        at if at == guide => Item::Guide,
        at if at <= guide + row.keys.len() => Item::Channel(row.keys[at - guide - 1].clone()),
        _ => Item::Clear,
    }
}

/// The last place the remote reaches: Clear, or the last channel (TV
/// Guide without channels) when Clear has nothing to clear.
fn last(row: &Row) -> usize {
    row.guide_at() + row.keys.len() + usize::from(clear_enabled(row))
}

/// Where the strip opens: on the first game that is not playing, or on
/// the Sports hub with none; without games, on the channel watched before
/// this one, or on TV Guide when there is none.
fn opening(row: &Row) -> usize {
    if row.hub {
        row.games
            .iter()
            .position(|key| Some(key) != row.playing.as_ref())
            .map_or(0, |at| at + 1)
    } else {
        usize::from(!row.keys.is_empty())
    }
}

/// The remote's focus on the strip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    focus: Item,
}

impl Strip {
    /// The strip as it opens: on the first live game not playing, else the
    /// Sports hub; without games, on the first channel, else TV guide.
    pub fn open(row: &Row) -> Self {
        Strip {
            focus: item_at(opening(row), row),
        }
    }

    pub fn focus(&self) -> &Item {
        &self.focus
    }

    /// The focused item's place in `row`, only while it is
    /// there: what OK acts on and a move starts from. A strip that changed
    /// under the focus never makes OK act on another item.
    pub fn exact(&self, row: &Row) -> Option<usize> {
        let guide = row.guide_at();
        match &self.focus {
            Item::Hub => row.hub.then_some(0),
            Item::Game(key) => row.games.iter().position(|k| k == key).map(|at| at + 1),
            Item::Guide => Some(guide),
            Item::Channel(key) => row
                .keys
                .iter()
                .position(|k| k == key)
                .map(|at| guide + at + 1),
            Item::Clear => clear_enabled(row).then_some(guide + row.keys.len() + 1),
        }
    }

    /// Where the focus shows: its item's place, or, when that left the
    /// strip, where the strip opens.
    pub fn index(&self, row: &Row) -> usize {
        self.exact(row).unwrap_or_else(|| opening(row))
    }

    /// The focus takes the item it shows on ([`Self::index`]). Returns
    /// whether it moved.
    pub fn settle(&mut self, row: &Row) -> bool {
        let item = item_at(self.index(row), row);
        let moved = item != self.focus;
        self.focus = item;
        moved
    }

    /// Moves `step` items along the strip, stopping at its ends. A focus
    /// whose item left the strip does not move: it settles first.
    pub fn step(&mut self, step: isize, row: &Row) {
        let Some(from) = self.exact(row) else {
            self.settle(row);
            return;
        };
        let to = (from as isize + step).clamp(0, last(row) as isize) as usize;
        self.focus = item_at(to, row);
    }

    /// What OK does on the focused item, if it is still in the strip.
    pub fn pick(&self, row: &Row) -> Option<Pick> {
        let guide = row.guide_at();
        match self.exact(row)? {
            0 if row.hub => Some(Pick::Hub),
            at if at < guide => Some(Pick::Game(at - 1)),
            at if at == guide => Some(Pick::Guide),
            at if at <= guide + row.keys.len() => Some(Pick::Channel(at - guide - 1)),
            _ => Some(Pick::Clear),
        }
    }

    /// A press focuses and picks its item only if it is still available.
    /// A stale press leaves the remote's focus alone.
    pub fn press(&mut self, item: Item, row: &Row) -> Option<Pick> {
        let candidate = Self { focus: item };
        let pick = candidate.pick(row)?;
        *self = candidate;
        Some(pick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The channels shown, the whole history.
    fn keys(names: &[&str]) -> Row {
        Row::new(names.iter().map(|name| (*name).to_owned()).collect(), false)
    }

    fn channel(key: &str) -> Item {
        Item::Channel(key.to_owned())
    }

    #[test]
    fn the_strip_leaves_out_the_channel_on_screen_and_stops_at_its_limit() {
        assert_eq!(channels(&[4, 9, 2], Some(4)), [9, 2]);
        assert_eq!(channels(&[4, 9, 2], Some(9)), [4, 2]);
        assert_eq!(channels(&[4, 9, 2], None), [4, 9, 2]);
        assert!(channels(&[4], Some(4)).is_empty(), "nothing to go back to");
        let long: Vec<usize> = (0..40).collect();
        let strip = channels(&long, Some(0));
        assert_eq!(strip.len(), LIMIT);
        assert_eq!(strip.first(), Some(&1));
        assert_eq!(strip.last(), Some(&LIMIT));
    }

    #[test]
    fn it_opens_on_the_previous_channel_or_on_the_guide() {
        let row = keys(&["b", "c"]);
        let strip = Strip::open(&row);
        assert_eq!(strip.focus(), &channel("b"));
        assert_eq!(strip.index(&row), 1);
        assert_eq!(strip.pick(&row), Some(Pick::Channel(0)));
        let empty = Strip::open(&Row::default());
        assert_eq!(empty.focus(), &Item::Guide);
        assert_eq!(empty.pick(&Row::default()), Some(Pick::Guide));
    }

    #[test]
    fn the_remote_moves_from_the_guide_to_clear_and_stops_at_the_ends() {
        let row = keys(&["b", "c"]);
        let mut strip = Strip::open(&row);
        strip.step(-1, &row);
        assert_eq!(strip.focus(), &Item::Guide);
        strip.step(-1, &row);
        assert_eq!(strip.focus(), &Item::Guide, "stops at the first");
        strip.step(2, &row);
        assert_eq!(strip.focus(), &channel("c"));
        strip.step(1, &row);
        assert_eq!(strip.focus(), &Item::Clear);
        assert_eq!(strip.pick(&row), Some(Pick::Clear));
        strip.step(1, &row);
        assert_eq!(strip.focus(), &Item::Clear, "stops at the last");
        assert_eq!(strip.index(&row), 3);
    }

    #[test]
    fn focus_follows_its_channel_and_settles_when_it_leaves() {
        let mut strip = Strip::open(&keys(&["b", "c", "d"]));
        strip.step(2, &keys(&["b", "c", "d"]));
        assert_eq!(strip.focus(), &channel("d"));
        // A channel played in another window moves d along: focus stays.
        let row = keys(&["a", "b", "c", "d"]);
        assert_eq!(strip.index(&row), 4);
        assert_eq!(strip.pick(&row), Some(Pick::Channel(3)));
        // d started playing: it shows on the first channel, but OK acts on
        // nothing until the focus settles there.
        let row = keys(&["a", "b", "c"]);
        assert_eq!(strip.index(&row), 1);
        assert_eq!(strip.pick(&row), None);
        strip.step(1, &row);
        assert_eq!(strip.focus(), &channel("a"), "a move first settles");
        assert!(!strip.settle(&row));
    }

    #[test]
    fn with_nothing_watched_clear_is_out_of_reach() {
        let mut strip = Strip::open(&keys(&["b"]));
        strip.step(1, &keys(&["b"]));
        assert_eq!(strip.focus(), &Item::Clear);
        // Cleared: Clear has nothing to act on, and the focus leaves it.
        let cleared = Row::default();
        assert!(!clear_enabled(&cleared));
        assert_eq!(strip.pick(&cleared), None);
        assert_eq!(strip.index(&cleared), 0);
        assert!(strip.settle(&cleared));
        assert_eq!(strip.focus(), &Item::Guide);
        strip.step(1, &cleared);
        assert_eq!(strip.focus(), &Item::Guide, "only the guide remains");
        assert_eq!(strip.press(Item::Clear, &cleared), None);
    }

    #[test]
    fn clear_stays_while_history_the_strip_leaves_out_remains() {
        // Only the channel playing (or blocked ones) watched: no channel
        // shows, and Clear still empties that history.
        let row = Row::new(Vec::new(), true);
        assert!(clear_enabled(&row));
        let mut strip = Strip::open(&row);
        assert_eq!(strip.focus(), &Item::Guide);
        strip.step(1, &row);
        assert_eq!(strip.focus(), &Item::Clear);
        assert_eq!(strip.pick(&row), Some(Pick::Clear));
    }

    #[test]
    fn stale_channel_press_keeps_the_remote_on_its_channel() {
        let row = keys(&["b", "c", "d"]);
        let mut strip = Strip::open(&row);
        strip.step(1, &row);
        assert_eq!(strip.focus(), &channel("c"));

        // A delayed press arrives after d leaves the strip.
        let refreshed = keys(&["b", "c"]);
        assert_eq!(strip.press(channel("d"), &refreshed), None);
        assert_eq!(strip.index(&refreshed), 2);
        assert_eq!(strip.pick(&refreshed), Some(Pick::Channel(1)));

        // Even if d returns first, OK still targets c until a fresh press.
        let restored = keys(&["d", "b", "c"]);
        assert_eq!(strip.pick(&restored), Some(Pick::Channel(2)));
        assert_eq!(strip.press(channel("d"), &restored), Some(Pick::Channel(0)));
        assert_eq!(strip.focus(), &channel("d"));
    }

    #[test]
    fn a_press_focuses_its_item_and_picks_it() {
        let row = keys(&["b", "c"]);
        let mut strip = Strip::open(&row);
        assert_eq!(strip.press(channel("c"), &row), Some(Pick::Channel(1)));
        assert_eq!(strip.focus(), &channel("c"));
        assert_eq!(strip.press(Item::Guide, &row), Some(Pick::Guide));
        assert_eq!(strip.press(channel("gone"), &row), None);
    }

    fn games(row: Row, games: &[&str], playing: Option<&str>) -> Row {
        row.with_games(
            games.iter().map(|game| (*game).to_owned()).collect(),
            playing.map(str::to_owned),
        )
    }

    #[test]
    fn live_games_come_first_and_it_opens_on_the_first_game_not_playing() {
        let row = games(keys(&["b"]), &["g1", "g2"], Some("g1"));
        let mut strip = Strip::open(&row);
        assert_eq!(strip.focus(), &Item::Game("g2".into()));
        assert_eq!(strip.pick(&row), Some(Pick::Game(1)));
        strip.step(-2, &row);
        assert_eq!(strip.focus(), &Item::Hub);
        assert_eq!(strip.pick(&row), Some(Pick::Hub));
        strip.step(3, &row);
        assert_eq!(strip.focus(), &Item::Guide);
        assert_eq!(strip.index(&row), 3);
        strip.step(1, &row);
        assert_eq!(strip.pick(&row), Some(Pick::Channel(0)));
        strip.step(9, &row);
        assert_eq!(strip.pick(&row), Some(Pick::Clear));
        // Only the game playing: the strip opens on the Sports hub.
        let alone = games(keys(&[]), &["g1"], Some("g1"));
        assert_eq!(Strip::open(&alone).focus(), &Item::Hub);
    }

    #[test]
    fn a_game_that_ends_under_the_focus_never_takes_an_ok() {
        let row = games(keys(&["b"]), &["g1", "g2"], None);
        let mut strip = Strip::open(&row);
        assert_eq!(strip.focus(), &Item::Game("g1".into()));
        let ended = games(keys(&["b"]), &["g2"], None);
        assert_eq!(strip.pick(&ended), None);
        assert!(strip.settle(&ended));
        assert_eq!(strip.focus(), &Item::Game("g2".into()));
        // The section gone: the hub and its games are out of reach.
        let none = keys(&["b"]);
        assert_eq!(strip.press(Item::Hub, &none), None);
        assert!(strip.settle(&none));
        assert_eq!(strip.focus(), &channel("b"));
    }
}
