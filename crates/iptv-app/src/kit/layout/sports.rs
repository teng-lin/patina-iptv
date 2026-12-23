//! Sports layout and navigation. Rust knows how games are arranged and
//! how the remote walks them. What a screen looks like belongs to its renderer.

use iptv_core::sports::Event;
use iptv_presentation::guide::Move;

/// A column of leagues' future games is this long; the last holds the rest.
const LANE_SECONDS: i64 = 3600;

/// How a custom Sports screen arranges its games. The renderer that is
/// loaded names one with `PATINA_SPORTS_GEOMETRY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SportsGeometry {
    /// One strip, with the groups in a row above it.
    Rail,
    /// Cards in reading order, up to four across.
    Grid,
    /// Leagues down, time across.
    Lanes,
    /// Larger cards, up to three across.
    Cards,
    /// One game under another.
    List,
    /// The author's own rows, repeated down the page.
    Rows(SportsRows),
}

/// Rows with gaps, such as `0|0,2|0,1,2`: each row's columns, filled in the
/// games' order and repeated until the games run out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SportsRows {
    /// One bit per column. The rows in use come first and are never empty.
    rows: [u8; Self::MOST],
}

impl SportsRows {
    /// Rows in a pattern, and columns in a row.
    const MOST: usize = 8;

    /// Exactly the written form, or nothing: a pattern that is wrong must not
    /// become one the author did not draw.
    fn parse(text: &str) -> Option<Self> {
        let mut rows = [0; Self::MOST];
        for (i, row) in text.split('|').enumerate() {
            let columns = rows.get_mut(i)?;
            for column in row.split(',') {
                let &[digit @ b'0'..=b'7'] = column.as_bytes() else {
                    return None;
                };
                let bit = 1u8 << (digit - b'0');
                // Strictly left to right.
                if *columns >= bit {
                    return None;
                }
                *columns |= bit;
            }
        }
        rows.iter().any(|row| row & 1 != 0).then_some(Self { rows })
    }

    /// Up to and including the furthest column any row uses.
    fn columns(self) -> usize {
        let used = self.rows.iter().fold(0, |used, row| used | row);
        (u8::BITS - used.leading_zeros()) as usize
    }

    fn cells(self) -> impl Iterator<Item = SportsCell> {
        self.rows
            .into_iter()
            .filter(|row| *row != 0)
            .cycle()
            .enumerate()
            .flat_map(|(y, row)| {
                (0..Self::MOST)
                    .filter(move |x| row & (1 << x) != 0)
                    .map(move |x| (y, x))
            })
    }
}

/// A game's place, as (row, column).
pub(crate) type SportsCell = (usize, usize);

/// Where one press of an arrow leads from the games.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SportsStep {
    Game(usize),
    /// Above the first row: the controls, or the groups when there are none.
    Above,
    Groups,
    Stay,
}

impl SportsGeometry {
    fn parse(name: &str) -> Option<Self> {
        if let Some(rows) = name.strip_prefix("rows:") {
            return SportsRows::parse(rows).map(Self::Rows);
        }
        Some(match name {
            "rail" => Self::Rail,
            "grid" => Self::Grid,
            "lanes" => Self::Lanes,
            "cards" => Self::Cards,
            "list" => Self::List,
            _ => return None,
        })
    }

    /// Groups and destinations open as a drawer over the page. The rail
    /// keeps its groups in view instead.
    pub(crate) fn drawer(self) -> bool {
        self != Self::Rail
    }

    /// The renderer's page kind, for those that fill the page with games
    /// and mark follows, feeds and start times on each.
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn board(self) -> &'static str {
        match self {
            Self::Cards => "cards",
            Self::List => "list",
            Self::Rows(_) => "rows",
            Self::Rail | Self::Grid | Self::Lanes => "",
        }
    }

    /// Columns in a window `w` by `h`. 0 is a single strip of any length.
    fn columns(self, w: f32, h: f32) -> usize {
        // One more column from each width on.
        let from = |widths: &[f32]| 1 + widths.iter().filter(|width| w >= **width).count();
        match self {
            Self::Rail if w >= 480. && h >= w * 1.42 => 2,
            Self::Rail => 0,
            Self::List => 1,
            Self::Rows(_) if w < 600. => 1,
            Self::Rows(rows) => rows.columns(),
            Self::Cards => from(&[620., 1030.]),
            Self::Grid | Self::Lanes if w < h => from(&[580.]),
            Self::Grid | Self::Lanes => from(&[580., 850., 1200.]),
        }
    }

    /// Each game's place, in the games' order.
    pub(crate) fn cells<'a>(
        self,
        events: impl Iterator<Item = &'a Event>,
        now: i64,
        columns: usize,
    ) -> Vec<SportsCell> {
        if self == Self::Lanes {
            return lanes(events, now, columns);
        }
        if let Self::Rows(rows) = self
            && columns > 1
        {
            return events.zip(rows.cells()).map(|(_, cell)| cell).collect();
        }
        events
            .enumerate()
            .map(|(i, _)| match columns {
                0 => (0, i),
                _ => (i / columns, i % columns),
            })
            .collect()
    }

    /// One arrow press from game `current`. It reads only the cells, so what
    /// is drawn and what the remote walks cannot differ.
    pub(crate) fn step(
        self,
        cells: &[SportsCell],
        current: Option<usize>,
        direction: Move,
    ) -> SportsStep {
        let at = current.and_then(|i| cells.get(i).map(|cell| (i, *cell)));
        let next = match at {
            // Lanes take any arrow as the way in, the others only Right.
            None if self == Self::Lanes || direction == Move::Right => {
                (!cells.is_empty()).then_some(0)
            }
            None => None,
            Some((i, cell)) if self == Self::Rail => rail_neighbor(cells, i, cell, direction),
            Some((_, cell)) => neighbor(cells, cell, direction),
        };
        match (next, direction) {
            (Some(i), _) => SportsStep::Game(i),
            (None, Move::Up) => SportsStep::Above,
            // A page of cards ends at its edge. Back opens its groups.
            (None, Move::Left) if at.is_some() && self.drawer() && self != Self::Lanes => {
                SportsStep::Stay
            }
            (None, Move::Left) => SportsStep::Groups,
            (None, Move::Down | Move::Right) => SportsStep::Stay,
        }
    }
}

/// The nearest game that way: the closest row, then the closest column. Left
/// and Right never leave the row, so in a single column they move nowhere.
fn neighbor(cells: &[SportsCell], (row, col): SportsCell, direction: Move) -> Option<usize> {
    cells
        .iter()
        .enumerate()
        .filter(|(_, (y, x))| match direction {
            Move::Up => *y < row,
            Move::Down => *y > row,
            Move::Left => *y == row && *x < col,
            Move::Right => *y == row && *x > col,
        })
        .min_by_key(|(i, (y, x))| (row.abs_diff(*y), col.abs_diff(*x), *i))
        .map(|(i, _)| i)
}

/// A strip is one line even where a tall window folds it: Left and Right
/// follow the order across the fold, Up and Down keep the column.
fn rail_neighbor(
    cells: &[SportsCell],
    i: usize,
    (row, col): SportsCell,
    direction: Move,
) -> Option<usize> {
    let same_column = |row: usize| cells.iter().position(|cell| *cell == (row, col));
    match direction {
        Move::Left => i.checked_sub(1),
        Move::Right => (i + 1 < cells.len()).then_some(i + 1),
        Move::Up => row.checked_sub(1).and_then(same_column),
        Move::Down => same_column(row + 1),
    }
}

/// A league per band, as many rows as its busiest hour: this hour, the next
/// two, and later or unknown starts.
fn lanes<'a>(events: impl Iterator<Item = &'a Event>, now: i64, columns: usize) -> Vec<SportsCell> {
    let mut leagues = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut heights = Vec::new();
    let mut slots = Vec::new();
    for e in events {
        let league = leagues
            .iter()
            .position(|l| *l == &e.league)
            .unwrap_or_else(|| {
                leagues.push(&e.league);
                heights.push(0usize);
                leagues.len() - 1
            });
        let offset = e.interval.map(|v| v.start().saturating_sub(now));
        let col = if iptv_presentation::sports::live_now(e.status, e.interval, now) {
            0
        } else {
            match offset {
                Some(t) if t <= 0 => 0,
                Some(t) if t < LANE_SECONDS => 1,
                Some(t) if t < 2 * LANE_SECONDS => 2,
                _ => 3,
            }
        }
        .min(columns.saturating_sub(1));
        let lane = counts.entry((league, col)).or_insert(0usize);
        slots.push((league, *lane, col));
        *lane += 1;
        heights[league] = heights[league].max(*lane);
    }
    let mut start = 0;
    for h in &mut heights {
        let rows = *h;
        *h = start;
        start += rows;
    }
    slots
        .into_iter()
        .map(|(league, lane, col)| (heights[league] + lane, col))
        .collect()
}

/// Whether the current shell has installed the Sports renderer. A native
/// fallback or a bundle without that renderer keeps the Classic layout.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Default)]
pub(crate) struct SportsRendererAvailable(pub(crate) bool);

#[cfg(feature = "mixed-screens")]
fn sports_layout(available: bool, spotlight: Option<&str>, matchday: Option<&str>) -> (bool, bool) {
    let show_spotlight = spotlight.map_or(available || matchday == Some("1"), |flag| flag == "1");
    let show_matchday = show_spotlight && matchday.map_or(spotlight.is_none(), |flag| flag == "1");
    (show_spotlight, show_matchday)
}

/// An explicit geometry wins, including an empty value for Classic.
/// With no override the active renderer selects its built-in default.
pub(crate) fn sports_geometry() -> Option<SportsGeometry> {
    // A desktop host built without Classic can still read a saved Classic
    // preference. Resolve it to the embedded layout instead of a blank page.
    if cfg!(patina_tsx_hub) {
        return configured_geometry().or(Some(SportsGeometry::Grid));
    }
    configured_geometry()
}

fn configured_geometry() -> Option<SportsGeometry> {
    if !cfg!(feature = "mixed-screens") {
        return None;
    }
    if let Some(value) = std::env::var_os("PATINA_SPORTS_GEOMETRY") {
        return SportsGeometry::parse(value.to_str()?);
    }
    #[cfg(not(feature = "mixed-screens"))]
    return None;
    #[cfg(feature = "mixed-screens")]
    default_geometry()
}

#[cfg(feature = "mixed-screens")]
fn default_geometry() -> Option<SportsGeometry> {
    let available = nsh_core::element::try_global::<SportsRendererAvailable>()
        .is_some_and(|state| state.get_untracked().0);
    match sports_layout(
        available,
        std::env::var("PATINA_SPORTS_SPOTLIGHT").ok().as_deref(),
        std::env::var("PATINA_SPORTS_MATCHDAY").ok().as_deref(),
    ) {
        (false, _) => None,
        (true, false) => Some(SportsGeometry::Rail),
        (true, true) => Some(
            if std::env::var("PATINA_SPORTS_TIMELINE").as_deref() == Ok("1") {
                SportsGeometry::Lanes
            } else {
                match std::env::var("PATINA_SPORTS_BOARD").as_deref() {
                    Ok("desk") => SportsGeometry::Cards,
                    Ok("centre") => SportsGeometry::List,
                    _ => SportsGeometry::Grid,
                }
            },
        ),
    }
}

/// A custom Sports screen is on. One press on a live game plays it full
/// screen, trying likely channels, and its guide is the way to recover.
pub(crate) fn sports_custom() -> bool {
    sports_geometry().is_some()
}

/// The custom screen's groups and destinations open as a drawer.
pub(crate) fn sports_drawer() -> bool {
    sports_geometry().is_some_and(SportsGeometry::drawer)
}

/// Columns for the renderer and the remote alike.
pub(crate) fn sports_columns() -> usize {
    let size = crate::kit::viewport::size();
    sports_geometry().map_or(0, |geometry| geometry.columns(size.width.0, size.height.0))
}

#[cfg(test)]
mod tests {
    use iptv_core::sports::{EventKey, EventStatus, LeagueKey};

    use super::*;
    use SportsGeometry::*;

    const ALL: [(&str, SportsGeometry); 5] = [
        ("rail", Rail),
        ("grid", Grid),
        ("lanes", Lanes),
        ("cards", Cards),
        ("list", List),
    ];

    /// `count` games in reading order.
    fn filled(count: usize, columns: usize) -> Vec<SportsCell> {
        (0..count)
            .map(|i| match columns {
                0 => (0, i),
                _ => (i / columns, i % columns),
            })
            .collect()
    }

    #[test]
    fn only_the_five_geometry_names_turn_a_custom_screen_on() {
        for (name, geometry) in ALL {
            assert_eq!(SportsGeometry::parse(name), Some(geometry));
        }
        for name in ["", "off", "1", "List", "spotlight", "centre"] {
            assert_eq!(SportsGeometry::parse(name), None, "{name:?}");
        }
    }

    #[test]
    fn a_list_changes_games_with_up_and_down_only() {
        for (w, h) in [(390., 844.), (1280., 800.), (3840., 2160.)] {
            assert_eq!(List.columns(w, h), 1);
        }
        let cells = filled(3, 1);
        for i in 0..cells.len() {
            for side in [Move::Left, Move::Right] {
                assert_eq!(List.step(&cells, Some(i), side), SportsStep::Stay, "{i}");
            }
        }
        assert_eq!(List.step(&cells, Some(0), Move::Down), SportsStep::Game(1));
        assert_eq!(List.step(&cells, Some(1), Move::Up), SportsStep::Game(0));
        assert_eq!(List.step(&cells, Some(2), Move::Down), SportsStep::Stay);
        assert_eq!(List.step(&cells, Some(0), Move::Up), SportsStep::Above);
    }

    #[test]
    fn cards_and_grids_stop_at_a_rows_ends_and_reach_a_short_last_row() {
        for geometry in [Cards, Grid] {
            let cells = filled(5, 3);
            let step = |i, direction| geometry.step(&cells, Some(i), direction);
            assert_eq!(step(0, Move::Right), SportsStep::Game(1));
            assert_eq!(step(2, Move::Right), SportsStep::Stay);
            assert_eq!(step(3, Move::Left), SportsStep::Stay);
            assert_eq!(step(2, Move::Down), SportsStep::Game(4));
            assert_eq!(step(4, Move::Down), SportsStep::Stay);
            assert_eq!(step(4, Move::Up), SportsStep::Game(1));
            assert_eq!(step(1, Move::Up), SportsStep::Above);
        }
    }

    #[test]
    fn a_rail_is_one_line_and_leaves_to_its_groups() {
        let strip = filled(3, 0);
        assert_eq!(Rail.step(&strip, Some(0), Move::Right), SportsStep::Game(1));
        assert_eq!(Rail.step(&strip, Some(0), Move::Left), SportsStep::Groups);
        assert_eq!(Rail.step(&strip, Some(1), Move::Up), SportsStep::Above);
        assert_eq!(Rail.step(&strip, Some(1), Move::Down), SportsStep::Stay);
        // Folded in a tall window it reads on across the fold.
        let folded = filled(5, 2);
        let step = |i, direction| Rail.step(&folded, Some(i), direction);
        assert_eq!(step(1, Move::Right), SportsStep::Game(2));
        assert_eq!(step(2, Move::Left), SportsStep::Game(1));
        assert_eq!(step(2, Move::Down), SportsStep::Game(4));
        assert_eq!(step(3, Move::Down), SportsStep::Stay);
        assert_eq!(step(3, Move::Up), SportsStep::Game(1));
    }

    #[test]
    fn lanes_skip_empty_hours_and_go_to_the_nearest_game() {
        // Two games now and one later in the first league, one later in the next.
        let cells = [(0, 0), (1, 0), (0, 3), (2, 3)];
        let step = |i, direction| Lanes.step(&cells, Some(i), direction);
        assert_eq!(step(0, Move::Right), SportsStep::Game(2));
        assert_eq!(step(1, Move::Right), SportsStep::Stay);
        assert_eq!(step(1, Move::Down), SportsStep::Game(3));
        assert_eq!(step(2, Move::Down), SportsStep::Game(1));
        assert_eq!(step(0, Move::Left), SportsStep::Groups);
        assert_eq!(step(2, Move::Up), SportsStep::Above);
    }

    #[test]
    fn a_page_with_no_game_focused_enters_as_before() {
        let cells = filled(2, 1);
        assert_eq!(List.step(&cells, None, Move::Right), SportsStep::Game(0));
        assert_eq!(List.step(&cells, None, Move::Down), SportsStep::Stay);
        assert_eq!(List.step(&cells, None, Move::Left), SportsStep::Groups);
        assert_eq!(Lanes.step(&cells, None, Move::Down), SportsStep::Game(0));
        for (_, geometry) in ALL {
            assert_eq!(geometry.step(&[], None, Move::Up), SportsStep::Above);
            assert_eq!(geometry.step(&[], None, Move::Right), SportsStep::Stay);
        }
    }

    #[test]
    fn columns_follow_the_window() {
        let columns = |geometry: SportsGeometry| {
            [
                (390., 844.),
                (600., 1000.),
                (900., 1440.),
                (849., 600.),
                (1100., 700.),
                (1920., 1080.),
            ]
            .map(|(w, h)| geometry.columns(w, h))
        };
        assert_eq!(columns(Rail), [0, 2, 2, 0, 0, 0]);
        assert_eq!(columns(Grid), [1, 2, 2, 2, 3, 4]);
        assert_eq!(columns(Lanes), columns(Grid));
        assert_eq!(columns(Cards), [1, 1, 2, 2, 3, 3]);
    }

    fn rows(pattern: &str) -> SportsGeometry {
        SportsGeometry::parse(pattern).expect("a valid pattern")
    }

    fn games(count: usize) -> Vec<Event> {
        (0..count)
            .map(|i| Event {
                key: EventKey(format!("game-{i}")),
                league: LeagueKey("league".into()),
                participants: Vec::new(),
                interval: None,
                status: EventStatus::Scheduled,
                scores: None,
            })
            .collect()
    }

    #[test]
    fn a_pattern_repeats_with_its_gaps_and_ends_with_the_games() {
        let pattern = rows("rows:0|0,2|0,1,2");
        let events = games(9);
        let cells = pattern.cells(events.iter(), 0, 3);
        let whole = [
            (0, 0),
            (1, 0),
            (1, 2),
            (2, 0),
            (2, 1),
            (2, 2),
            (3, 0),
            (4, 0),
            (4, 2),
        ];
        assert_eq!(cells, whole);
        // Fewer games leave the last row short, never moved.
        for count in 0..whole.len() {
            assert_eq!(pattern.cells(events[..count].iter(), 0, 3), whole[..count]);
        }
        assert_eq!(pattern.columns(3840., 2160.), 3);
        assert_eq!(rows("rows:0|5").columns(600., 844.), 6);
        assert_eq!(rows("rows:0,7").columns(600., 844.), 8);
    }

    #[test]
    fn a_narrow_pattern_folds_for_both_focus_and_drawing() {
        let pattern = rows("rows:0|0,2|0,1,2");
        let columns = pattern.columns(390., 844.);
        assert_eq!(columns, 1);
        let cells = pattern.cells(games(6).iter(), 0, columns);
        assert_eq!(cells, filled(6, 1));
        assert_eq!(pattern.step(&cells, Some(1), Move::Right), SportsStep::Stay);
        assert_eq!(
            pattern.step(&cells, Some(1), Move::Down),
            SportsStep::Game(2)
        );
    }

    #[test]
    fn a_pattern_that_is_not_exactly_right_is_refused() {
        for good in [
            "rows:0",
            "rows:1,3|0",
            "rows:0,1,2,3,4,5,6,7",
            "rows:0|0|0|0|0|0|0|0",
        ] {
            assert!(SportsGeometry::parse(good).is_some(), "{good}");
        }
        for bad in [
            "rows",
            "rows:",
            "rows:|0",
            "rows:0|",
            "rows:0||0",
            "rows:0,",
            "rows:,0",
            "rows:0,8",
            "rows:00",
            "rows:-1,0",
            "rows:+0",
            "rows:0, 1",
            "rows: 0",
            "rows:0,0",
            "rows:0,2,1",
            "rows:1|2,3",
            "rows:0|0|0|0|0|0|0|0|0",
            "rows:0;1",
            "rows:\u{0660}",
            "ROWS:0",
        ] {
            assert_eq!(SportsGeometry::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn arrows_in_a_pattern_cross_gaps_and_go_to_the_nearest_game() {
        let pattern = rows("rows:0|0,2|0,1,2");
        let cells = pattern.cells(games(8).iter(), 0, 3);
        let step = |i, direction| pattern.step(&cells, Some(i), direction);
        assert_eq!(step(1, Move::Right), SportsStep::Game(2));
        assert_eq!(step(2, Move::Left), SportsStep::Game(1));
        assert_eq!(step(2, Move::Right), SportsStep::Stay);
        assert_eq!(step(0, Move::Left), SportsStep::Stay);
        assert_eq!(step(0, Move::Right), SportsStep::Stay);
        assert_eq!(step(2, Move::Down), SportsStep::Game(5));
        // As near to column 0 as to 2: the first of them.
        assert_eq!(step(4, Move::Up), SportsStep::Game(1));
        assert_eq!(step(5, Move::Down), SportsStep::Game(6));
        assert_eq!(step(7, Move::Down), SportsStep::Stay);
        assert_eq!(step(0, Move::Up), SportsStep::Above);
    }

    #[test]
    fn every_game_of_a_pattern_can_be_reached_and_left() {
        for text in [
            "rows:0",
            "rows:0|0,2|0,1,2",
            "rows:3|0,7|1",
            "rows:1,3,5|0,2,4,6|7",
        ] {
            let pattern = rows(text);
            for count in 1..30 {
                let cells = pattern.cells(games(count).iter(), 0, pattern.columns(1440., 900.));
                let mut seen = std::collections::BTreeSet::from([0]);
                let mut next = vec![0];
                while let Some(i) = next.pop() {
                    for direction in [Move::Up, Move::Down, Move::Left, Move::Right] {
                        if let SportsStep::Game(to) = pattern.step(&cells, Some(i), direction)
                            && seen.insert(to)
                        {
                            next.push(to);
                        }
                    }
                }
                assert_eq!(seen.len(), count, "{text} with {count} games");
                // Up always climbs to the controls.
                let mut at = count - 1;
                while let SportsStep::Game(above) = pattern.step(&cells, Some(at), Move::Up) {
                    assert!(cells[above].0 < cells[at].0, "{text}");
                    at = above;
                }
                assert_eq!(pattern.step(&cells, Some(at), Move::Up), SportsStep::Above);
            }
        }
    }
}

#[cfg(all(test, feature = "mixed-screens"))]
mod sports_layout_tests {
    use super::sports_layout;

    #[test]
    fn mixed_sports_defaults_to_matchday_and_preserves_explicit_layouts() {
        assert_eq!(sports_layout(true, None, None), (true, true));
        assert_eq!(sports_layout(false, None, None), (false, false));
        assert_eq!(sports_layout(true, Some("0"), Some("1")), (false, false));
        assert_eq!(sports_layout(true, Some("1"), None), (true, false));
        assert_eq!(sports_layout(true, None, Some("0")), (true, false));
        assert_eq!(sports_layout(true, Some("1"), Some("1")), (true, true));
    }
}
