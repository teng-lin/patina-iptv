//! What airs around the guide's time cursor: the focused programme's
//! successor, and the visible rows beside it at the same minute.
//!
//! The native grid keeps its cursor, scrolling and actions. The rows carry no
//! identity: `Lineup::targets` keeps it here, for commands of a full-screen
//! layout to check against.

use iptv_core::guide::{Airing, Listing, Program, Schedule, unix_of};
use iptv_presentation::guide::Focus;
use iptv_presentation::lists::ListView;
use nsh_core::prelude::*;

use super::super::span;
use super::{ChannelTarget, ProgramTarget};
use crate::clock;
use crate::kit::listing_labels;

/// Rows shown on each side of the focused one.
const BESIDE: usize = 3;

/// Rows a layout for the whole screen gets.
pub(super) const PAGE: usize = 9;

/// The least height of a row in a guide that fills its page, so that a window of
/// any height gets rows down to its bottom.
const FILLED_ROW: f32 = 56.0;
/// The most rows such a guide gets.
const FILLED_MOST: usize = 32;

/// How many rows a guide for the whole screen gets: `PAGE`, or enough to fill a
/// window this tall when it asks for that (`guideRows = "fill"`).
pub(super) fn page_rows(fill: Option<f32>) -> usize {
    fill.map_or(PAGE, |height| {
        ((height / FILLED_ROW).ceil() as usize).clamp(PAGE, FILLED_MOST)
    })
}

/// How many rows a guide that scrolls by itself gets: the most a window shows,
/// and some above and below for the next moment of the scroll.
pub(super) const WINDOW: usize = FILLED_MOST + 16;

/// How far a row's programmes reach before and after the cursor, in minutes. A
/// timeline starts at the half hour before the cursor.
const BEFORE: i32 = 30;
const AFTER: i32 = 180;

/// The most programmes read on each side, for a guide made of tiny ones.
const AIRINGS: usize = 40;

/// Which rows to read.
#[derive(Clone, Copy)]
pub(super) enum Extent {
    /// Those beside the focus that the native grid shows.
    Beside(Option<(usize, usize)>),
    /// This many rows around the focus ([`page_rows`]). The focused row always
    /// has a place, so a refused channel stands there without its name.
    Page(usize),
    /// `rows` rows from `first`, wherever the focus is, or as near as the list's
    /// end lets them be. Each has its place: a refused channel's says only that.
    Window { first: usize, rows: usize },
}

impl Extent {
    fn whole_screen(self) -> bool {
        matches!(self, Self::Page(_) | Self::Window { .. })
    }
}

/// One channel at the cursor's minute.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideLineupRow {
    /// Empty means no reuse. Scoped to this binding, never a command.
    pub row_key: String,
    pub channel: String,
    /// Empty when `state` is `hidden`.
    pub title: String,
    pub time_span: String,
    /// `title`, `gap`, `loading`, `hidden` (a score the viewer keeps hidden) or
    /// `unavailable` (the focused row of a full-screen layout, when its channel
    /// is refused).
    pub state: String,
    /// Airing now, which can differ from the cursor's minute.
    pub live: bool,
    pub playing: bool,
    pub focused: bool,
    pub start_offset_minutes: Option<i32>,
    pub end_offset_minutes: Option<i32>,
    pub next: GuideLineupNext,
    /// Every known programme near the cursor, in order, with the row's own and
    /// `next`: from half an hour before it to three hours after. Empty outside a
    /// full-screen layout.
    pub airings: Vec<GuideLineupNext>,
    /// Plays the row or opens its details. On an `unavailable` row it asks
    /// for the PIN or says it is blocked. 0 outside a full-screen layout.
    pub select: u32,
    /// Focuses the row and opens its menu.
    pub menu: u32,
}

/// The programme after a row's own. Empty when it is not known.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideLineupNext {
    pub start_offset_minutes: Option<i32>,
    pub end_offset_minutes: Option<i32>,
    pub title: String,
    pub time_span: String,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Lineup {
    pub(super) time: String,
    pub(super) next: GuideLineupNext,
    pub(super) rows: Vec<GuideLineupRow>,
    /// What each row stood for. None where it cannot be told apart safely.
    pub(super) logos: Vec<Option<String>>,
    pub(super) generation: u64,
    pub(super) access: Option<(u64, u64, u64)>,
    pub(super) positions: Vec<Option<usize>>,
    /// Each row's place in the list.
    pub(super) places: Vec<usize>,
    /// How many rows lie around the focus. The others are a scrolled window's.
    pub(super) beside: usize,
    pub(super) targets: Vec<Option<ProgramTarget>>,
}

/// The parts of the native focus the rows depend on, so moves between panes
/// do not read the guide again.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Place {
    row: usize,
    cursor: i32,
    window: i32,
    visible: i32,
    now: i32,
}

impl From<Focus> for Place {
    fn from(focus: Focus) -> Self {
        Self {
            row: focus.channel,
            cursor: focus.cursor,
            window: focus.window,
            visible: focus.visible,
            now: focus.now,
        }
    }
}

impl Lineup {
    /// Adds the rows of a scrolled window that are not here yet.
    pub(super) fn extend(&mut self, window: Self) {
        let known = self.places.clone();
        let fields = window.rows.into_iter().zip(window.logos);
        let fields = fields.zip(window.positions.into_iter().zip(window.targets));
        for (place, ((row, logo), (position, target))) in window.places.into_iter().zip(fields) {
            if !known.contains(&place) {
                self.rows.push(row);
                self.logos.push(logo);
                self.positions.push(position);
                self.targets.push(target);
                self.places.push(place);
            }
        }
    }
}

impl Place {
    /// Whether `minute` can be read on `channel` without asking for a stored
    /// day: the native grid reads its own window, and later or recent listings
    /// are in memory. Any other read could start a page load.
    fn readable(self, catalog: &dyn Schedule, channel: usize, minute: i32) -> bool {
        if (self.window..self.window.saturating_add(self.visible)).contains(&minute) {
            return true;
        }
        iptv_guide::combined::epg_channel(catalog, channel).is_none_or(|(epg, local)| {
            epg.loaded_from()
                .is_none_or(|from| epg.stored_epg_time(local, unix_of(catalog, minute)) >= from)
        })
    }
}

/// The rows from `BESIDE` above to `BESIDE` below the focus that the grid
/// shows. Only the focused row until the grid reports what it shows, or when
/// the focus is scrolled out of view.
fn shown(row: usize, visible: Option<(usize, usize)>) -> std::ops::RangeInclusive<usize> {
    match visible {
        Some((first, last)) if (first..=last).contains(&row) => {
            first.max(row.saturating_sub(BESIDE))..=last.min(row.saturating_add(BESIDE))
        }
        _ => row..=row,
    }
}

/// `rows` rows with the focus in the middle, or as near as the list's ends let
/// it be.
fn page(row: usize, len: usize, rows: usize) -> std::ops::RangeInclusive<usize> {
    let first = row.saturating_sub(rows / 2).min(len.saturating_sub(rows));
    first..=(first + rows - 1).max(row)
}

/// A listing's words and what they are. A title that looks scored stays
/// hidden in every list while scores are, not only in Recently watched: these
/// rows show channels the viewer did not choose.
fn words(listing: Option<Listing>) -> (&'static str, String) {
    let state = match &listing {
        Some(Listing::Title(_) | Listing::Live(_)) => "title",
        Some(Listing::Loading) => "loading",
        Some(Listing::Gap) | None => "gap",
    };
    let text = listing_labels::listing(listing);
    if state != "title" || text.is_empty() {
        return (state, text);
    }
    let safe = listing_labels::history_title(text, true);
    (if safe.is_empty() { "hidden" } else { state }, safe)
}

/// The programmes around `program`, which is at the cursor, in order. Gaps are
/// among them. Stops where reading on could start a page load.
fn around(catalog: &dyn Schedule, place: Place, channel: usize, program: Program) -> Vec<Program> {
    let at = |minute: i32| {
        place
            .readable(catalog, channel, minute)
            .then(|| catalog.program_at(channel, minute))
    };
    let mut programs = std::collections::VecDeque::from([program]);
    let mut first = program;
    for _ in 0..AIRINGS {
        if first.start <= place.cursor.saturating_sub(BEFORE) {
            break;
        }
        match at(first.start.saturating_sub(1)) {
            Some(before) if before.start < first.start && before.end <= first.start => {
                programs.push_front(before);
                first = before;
            }
            _ => break,
        }
    }
    let mut last = program;
    for _ in 0..AIRINGS {
        if last.end >= place.cursor.saturating_add(AFTER) {
            break;
        }
        match at(last.end) {
            Some(after) if after.start >= last.end && after.end > last.end => {
                programs.push_back(after);
                last = after;
            }
            _ => break,
        }
    }
    programs.into()
}

/// `allows` answers for a catalog channel, and `includes` for one of its
/// programmes. A channel either refuses is left out without a trace.
pub(super) fn read(
    view: &ListView,
    place: Place,
    extent: Extent,
    allows: impl Fn(usize) -> bool,
    includes: impl Fn(usize, Program) -> bool,
    label: impl Fn(String) -> String,
) -> Lineup {
    let catalog = &**view.catalog();
    let range = match extent {
        Extent::Beside(visible) => shown(place.row, visible),
        Extent::Page(rows) => page(place.row, view.channel_count(), rows),
        Extent::Window { first, rows } => {
            let len = view.channel_count();
            let first = first.min(len.saturating_sub(rows));
            first..=(first + rows).min(len).saturating_sub(1)
        }
    };
    let (rows, metadata): (Vec<_>, Vec<_>) = range
        .filter_map(|row| {
            let channel = view.channel(row)?;
            let refused = || {
                let kept = match extent {
                    Extent::Beside(_) => false,
                    Extent::Page(_) => row == place.row,
                    Extent::Window { .. } => true,
                };
                kept.then(|| {
                    let refused = GuideLineupRow {
                        state: "unavailable".to_owned(),
                        focused: row == place.row,
                        ..GuideLineupRow::default()
                    };
                    (refused, ((row, None), (None, None)))
                })
            };
            if !catalog.channel_usable(channel)
                || !allows(channel)
                || !place.readable(catalog, channel, place.cursor)
            {
                return refused();
            }
            let program = catalog.program_at(channel, place.cursor);
            if !includes(channel, program) {
                return refused();
            }
            let named = |program: Program| {
                if !includes(channel, program) {
                    return None;
                }
                let (state, title) = words(catalog.listing(channel, program));
                (state == "title" && !title.is_empty()).then(|| GuideLineupNext {
                    title,
                    time_span: span(program),
                    start_offset_minutes: Some(program.start.saturating_sub(place.cursor)),
                    end_offset_minutes: Some(program.end.saturating_sub(place.cursor)),
                })
            };
            let next = place
                .readable(catalog, channel, program.end)
                .then(|| catalog.program_at(channel, program.end))
                .filter(|after| after.start >= program.end)
                .and_then(named)
                .unwrap_or_default();
            let airings = if extent.whole_screen() {
                around(catalog, place, channel, program)
                    .into_iter()
                    .filter_map(named)
                    .collect()
            } else {
                Vec::new()
            };
            let (state, title) = words(catalog.listing(channel, program));
            let target = catalog.channel_key(channel).map(|key| ProgramTarget {
                channel: ChannelTarget::Key(key),
                start: unix_of(catalog, program.start),
                end: unix_of(catalog, program.end),
            });
            let timed = state == "title" && !title.is_empty();
            let shown = GuideLineupRow {
                start_offset_minutes: timed.then(|| program.start.saturating_sub(place.cursor)),
                end_offset_minutes: timed.then(|| program.end.saturating_sub(place.cursor)),
                row_key: String::new(),
                channel: listing_labels::history_channel(
                    label(catalog.channel_name(channel)),
                    true,
                ),
                title,
                time_span: span(program),
                state: state.to_owned(),
                playing: false,
                live: program.airing(place.now) == Airing::Live,
                focused: row == place.row,
                next,
                airings,
                select: 0,
                menu: 0,
            };
            Some((
                shown,
                (
                    (row, Some(channel)),
                    (
                        target,
                        crate::kit::content_image::channel_logo(catalog, channel),
                    ),
                ),
            ))
        })
        .unzip();
    if rows.is_empty() {
        return Lineup::default();
    }
    let (positions, metadata): (Vec<_>, Vec<_>) = metadata.into_iter().unzip();
    let (targets, logos) = metadata.into_iter().unzip();
    let (places, positions): (Vec<_>, Vec<_>) = positions.into_iter().unzip();
    Lineup {
        logos,
        time: clock(place.cursor),
        next: rows
            .iter()
            .find(|row| row.focused)
            .map(|row| row.next.clone())
            .unwrap_or_default(),
        beside: rows.len(),
        rows,
        targets,
        positions,
        places,
        ..Lineup::default()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use iptv_epg::{
        ChannelKey, EpgRef, FeedId, GuideStore as EpgStore, MatchKind, ProgramData, SourceBuilder,
        StoreOptions,
    };
    use iptv_guide::pages::PagedWindow;
    use iptv_guide::{EpgSchedule, GuideChannel, Organization};
    use iptv_presentation::lists::ChannelList;

    use super::*;

    const NOW: i64 = 1_800_000_000;
    const HOUR: i64 = 3600;

    /// Channels `ch-0`.. with one listing per `(channel, start, stop, title)`.
    fn schedule(channels: usize, listings: &[(usize, i64, i64, &str)]) -> EpgSchedule {
        let key = |i: usize| ChannelKey::new(format!("ch-{i}"));
        let mut builder = SourceBuilder::new(FeedId(1), 0, StoreOptions::default(), NOW);
        for (channel, start, stop, title) in listings {
            builder.push_data(
                &format!("epg-{channel}"),
                &ProgramData {
                    start: *start,
                    stop: Some(*stop),
                    title,
                    ..Default::default()
                },
            );
        }
        let mut store = EpgStore::new();
        store.replace_source(builder.finish());
        store.set_matches(
            (0..channels)
                .map(|i| {
                    (
                        key(i),
                        vec![EpgRef {
                            source: FeedId(1),
                            epg_id: format!("epg-{i}"),
                            kind: MatchKind::TvgId,
                        }],
                    )
                })
                .collect::<HashMap<_, _>>(),
        );
        EpgSchedule::new(
            vec![(
                "Synthetic".into(),
                (0..channels)
                    .map(|i| GuideChannel {
                        key: key(i),
                        name: format!("Channel {i}"),
                        number: 1,
                        catchup_days: 0,
                    })
                    .collect(),
            )],
            store,
            NOW,
        )
    }

    fn view(schedule: EpgSchedule) -> ListView {
        let channels = (0..schedule.channel_count()).collect();
        ListView::new(Rc::new(schedule), Rc::new(ChannelList::new(0, channels)))
    }

    /// Labels read the clock, language and Sports context.
    fn in_runtime(body: impl FnOnce()) {
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) =
            nsh_core::element::create_root(|| crate::kit::i18n::in_language("en", body));
        owner.dispose();
    }

    /// The focus on `row` at `cursor`, in a two-hour window that starts there.
    fn place(row: usize, cursor: i32) -> Place {
        Place {
            row,
            cursor,
            window: cursor,
            visible: 120,
            now: 0,
        }
    }

    fn lineup(view: &ListView, place: Place, visible: Option<(usize, usize)>) -> Lineup {
        read(
            view,
            place,
            Extent::Beside(visible),
            |_| true,
            |_, _| true,
            |name| name,
        )
    }

    fn channels(lineup: &Lineup) -> Vec<&str> {
        lineup.rows.iter().map(|r| r.channel.as_str()).collect()
    }

    #[test]
    fn rows_follow_the_cursor_and_the_successor_is_the_focused_channels() {
        in_runtime(|| {
            let view = view(schedule(
                2,
                &[
                    (0, NOW, NOW + HOUR, "Amber"),
                    (0, NOW + HOUR, NOW + 2 * HOUR, "Birch"),
                    (1, NOW, NOW + 2 * HOUR, "Cedar"),
                    (1, NOW + 2 * HOUR, NOW + 3 * HOUR, "Dune"),
                ],
            ));
            let now = lineup(&view, place(0, 0), Some((0, 1)));
            assert_eq!(now.time, clock(0));
            assert_eq!(now.next.title, "Birch");
            assert_eq!(now.rows[0].next, now.next);
            assert_eq!(now.rows[1].next.title, "Dune");
            assert_eq!(
                now.next.time_span,
                span(Program {
                    start: 60,
                    end: 120
                })
            );
            let titles = |l: &Lineup| {
                l.rows
                    .iter()
                    .map(|r| (r.title.clone(), r.live, r.focused))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                titles(&now),
                [("Amber".into(), true, true), ("Cedar".into(), true, false)]
            );

            // An hour on, the long programme still airs now and the first does not.
            let later = lineup(&view, place(0, 60), Some((0, 1)));
            assert_eq!(later.time, clock(60));
            let long = &later.rows[1];
            assert_eq!(long.start_offset_minutes, Some(-60));
            assert_eq!(long.end_offset_minutes, Some(60));
            assert_eq!(long.next.start_offset_minutes, Some(60));
            assert_eq!(long.next.end_offset_minutes, Some(120));
            assert_eq!(later.rows[0].start_offset_minutes, Some(0));
            assert_eq!(
                titles(&later),
                [("Birch".into(), false, true), ("Cedar".into(), true, false)]
            );
            // Nothing is listed after it.
            assert_eq!(later.next, GuideLineupNext::default());
        });
    }

    #[test]
    fn a_page_row_carries_every_programme_its_timeline_shows() {
        in_runtime(|| {
            const MINUTE: i64 = 60;
            let half = 30 * MINUTE;
            let view = view(schedule(
                1,
                &[
                    (0, NOW - 10 * HOUR, NOW - HOUR, "Too early"),
                    (0, NOW - 20 * MINUTE, NOW, "Amber"),
                    (0, NOW, NOW + half, "Birch"),
                    (0, NOW + half, NOW + 2 * half, "Cedar"),
                    (0, NOW + 2 * half, NOW + 3 * half, "Dune"),
                    // Nothing from 90 to 120.
                    (0, NOW + 4 * half, NOW + 5 * half, "Elm"),
                    (0, NOW + 9 * half, NOW + 10 * half, "Too late"),
                ],
            ));
            let read = |extent, hidden: &str| {
                let hidden = hidden.to_owned();
                let listed = view.catalog().clone();
                let titled =
                    move |channel, program| words(listed.listing(channel, program)).1 != hidden;
                let page = read(&view, place(0, 5), extent, |_| true, titled, |name| name);
                page.rows[0].clone()
            };
            let titles = |row: &GuideLineupRow| {
                let of = |a: &GuideLineupNext| (a.title.clone(), a.start_offset_minutes.unwrap());
                row.airings.iter().map(of).collect::<Vec<_>>()
            };
            let row = read(Extent::Page(PAGE), "");
            assert_eq!(
                titles(&row),
                [
                    ("Amber".into(), -25),
                    ("Birch".into(), -5),
                    ("Cedar".into(), 25),
                    ("Dune".into(), 55),
                    ("Elm".into(), 115)
                ]
            );
            assert_eq!(row.title, "Birch");
            assert_eq!(row.next, row.airings[2]);
            // One the viewer may not see is left out, not the ones after it.
            let titles = titles(&read(Extent::Page(PAGE), "Cedar"));
            assert_eq!(titles.len(), 4);
            assert!(titles.iter().all(|(title, _)| title != "Cedar"));
            // The small summary beside the native grid needs only the next one.
            assert!(read(Extent::Beside(None), "").airings.is_empty());
        });
    }

    #[test]
    fn only_rows_on_screen_near_the_focus_are_read() {
        in_runtime(|| {
            let view = view(schedule(20, &[]));
            let read = |row, visible| lineup(&view, place(row, 0), visible).rows.len();
            assert_eq!(read(10, Some((0, 19))), 2 * BESIDE + 1);
            assert_eq!(
                channels(&lineup(&view, place(10, 0), Some((9, 11)))),
                ["Channel 9", "Channel 10", "Channel 11"]
            );
            assert_eq!(read(0, Some((0, 19))), BESIDE + 1);
            // Not laid out yet, and scrolled away: the focused row alone.
            assert_eq!(read(10, None), 1);
            assert_eq!(read(10, Some((0, 5))), 1);
            // A stale range or focus past the end of the list reads nothing.
            assert!(lineup(&view, place(25, 0), Some((20, 29))) == Lineup::default());
        });
    }

    #[test]
    fn a_guide_that_fills_its_page_gets_rows_down_to_the_bottom() {
        assert_eq!(page_rows(None), PAGE);
        assert_eq!(page_rows(Some(300.0)), PAGE);
        for height in [800.0, 1080.0, 1678.0] {
            assert!(page_rows(Some(height)) as f32 * FILLED_ROW >= height);
        }
        assert_eq!(page_rows(Some(9000.0)), FILLED_MOST);
        // The focus is mid-page, and the page stays full at the list's ends.
        assert_eq!(page(30, 60, 20), 20..=39);
        assert_eq!(page(2, 60, 20), 0..=19);
        assert_eq!(page(59, 60, 20), 40..=59);
        assert_eq!(page(3, 5, 20), 0..=19, "a short list ends the rows itself");
    }

    #[test]
    fn a_scrolled_window_adds_its_rows_in_their_places_and_never_names_a_refused_one() {
        in_runtime(|| {
            let view = view(schedule(200, &[]));
            let read = |extent| {
                read(
                    &view,
                    place(4, 0),
                    extent,
                    |channel| channel != 101,
                    |_, _| true,
                    |name| name,
                )
            };
            let window = |first| read(Extent::Window { first, rows: 5 });
            let mut page = read(Extent::Page(PAGE));
            page.extend(window(100));
            assert_eq!(page.beside, PAGE);
            assert_eq!(page.places[..PAGE], [0, 1, 2, 3, 4, 5, 6, 7, 8]);
            assert_eq!(page.places[PAGE..], [100, 101, 102, 103, 104]);
            assert_eq!(page.rows[PAGE].channel, "Channel 100");
            assert_eq!(page.rows.iter().filter(|row| row.focused).count(), 1);
            let refused = &page.rows[PAGE + 1];
            assert_eq!(refused.state, "unavailable");
            assert!(refused.channel.is_empty() && page.targets[PAGE + 1].is_none());
            for len in [page.logos.len(), page.targets.len(), page.positions.len()] {
                assert_eq!(len, page.rows.len());
            }
            // A row both have is there once, and the end of the list keeps the window full.
            let mut page = read(Extent::Page(PAGE));
            page.extend(window(6));
            assert_eq!(page.places, (0..=10).collect::<Vec<_>>());
            assert_eq!(window(999).places, [195, 196, 197, 198, 199]);
        });
    }

    #[test]
    fn a_page_keeps_its_size_at_the_ends_and_hides_who_a_refused_focus_is() {
        in_runtime(|| {
            let view = view(schedule(20, &[(5, NOW, NOW + HOUR, "Amber")]));
            let read = |row, allows: fn(usize) -> bool| {
                read(
                    &view,
                    place(row, 0),
                    Extent::Page(PAGE),
                    allows,
                    |_, _| true,
                    |name| name,
                )
            };
            for row in [0, 5, 19] {
                let page = read(row, |_| true);
                assert_eq!(page.rows.len(), PAGE);
                assert_eq!(page.targets.len(), PAGE);
                let focused = page.rows.iter().find(|r| r.focused).unwrap();
                assert_eq!(focused.channel, format!("Channel {row}"));
            }

            let locked = read(5, |channel| channel != 5 && channel != 6);
            // The neighbour goes. The focus keeps a place that says nothing.
            assert_eq!(locked.rows.len(), PAGE - 1);
            let (row, target) = locked
                .rows
                .iter()
                .zip(&locked.targets)
                .find(|(row, _)| row.focused)
                .unwrap();
            let blank = GuideLineupRow {
                state: "unavailable".to_owned(),
                focused: true,
                ..GuideLineupRow::default()
            };
            assert_eq!(*row, blank);
            assert!(target.is_none());
            assert_eq!(locked.next, GuideLineupNext::default());
        });
    }

    #[test]
    fn refused_channels_leave_no_row_and_no_successor() {
        in_runtime(|| {
            let listings = [
                (0, NOW, NOW + HOUR, "Amber"),
                (1, NOW, NOW + HOUR, "Birch"),
                (1, NOW + HOUR, NOW + 2 * HOUR, "Cedar"),
                (2, NOW, NOW + HOUR, "Dune"),
            ];
            // Blocked in the playlist's organization.
            let blocked = schedule(3, &listings);
            let mut organization = Organization::default();
            organization.blocks.channels.insert("ch-1".to_owned());
            blocked.set_organization(organization);
            let blocked_view = view(blocked);
            assert!(!blocked_view.catalog().channel_usable(1));
            let beside = lineup(&blocked_view, place(0, 0), Some((0, 2)));
            assert_eq!(channels(&beside), ["Channel 0", "Channel 2"]);
            let on_it = lineup(&blocked_view, place(1, 0), Some((0, 2)));
            assert_eq!(channels(&on_it), ["Channel 0", "Channel 2"]);
            assert_eq!(on_it.next, GuideLineupNext::default());

            // Refused by the parental check.
            let open = view(schedule(3, &listings));
            assert_eq!(lineup(&open, place(1, 0), Some((0, 2))).next.title, "Cedar");
            let gated = |allows: fn(usize) -> bool| {
                read(
                    &open,
                    place(1, 0),
                    Extent::Beside(Some((0, 2))),
                    allows,
                    |_, _| true,
                    |n| n,
                )
            };
            let locked = gated(|channel| channel != 1);
            assert_eq!(channels(&locked), ["Channel 0", "Channel 2"]);
            assert_eq!(locked.next, GuideLineupNext::default());
            assert!(gated(|_| false) == Lineup::default());

            // A programme outside the open game guide.
            let game = read(
                &open,
                place(1, 0),
                Extent::Beside(Some((0, 2))),
                |_| true,
                |channel, program| channel == 1 && program.start == 0,
                |n| n,
            );
            assert_eq!(channels(&game), ["Channel 1"]);
            assert_eq!(game.next, GuideLineupNext::default());
            assert_eq!(game.rows[0].next, GuideLineupNext::default());
        });
    }

    #[test]
    fn hidden_scores_and_gaps_are_marked_and_never_offered_as_next() {
        in_runtime(|| {
            // No Sports context: scores are hidden.
            let scored = "Northport 2-1 Lake City (FT)";
            let view = view(schedule(
                3,
                &[
                    (0, NOW, NOW + HOUR, "Amber"),
                    (0, NOW + HOUR, NOW + 2 * HOUR, scored),
                    (1, NOW, NOW + HOUR, scored),
                ],
            ));
            let lineup = lineup(&view, place(0, 0), Some((0, 2)));
            assert_eq!(lineup.next, GuideLineupNext::default());
            let states: Vec<_> = lineup.rows.iter().map(|r| r.state.as_str()).collect();
            assert_eq!(states, ["title", "hidden", "gap"]);
            assert_eq!(lineup.rows[1].title, "");
            for row in &lineup.rows[1..] {
                assert_eq!(row.start_offset_minutes, None);
                assert_eq!(row.end_offset_minutes, None);
            }
        });
    }

    #[test]
    fn the_successor_never_asks_for_a_stored_day() {
        in_runtime(|| {
            const DAY: i64 = 24 * HOUR;
            let requests = Rc::new(Cell::new(0));
            let seen = Rc::clone(&requests);
            let paged = schedule(1, &[(0, NOW, NOW + 4 * HOUR, "Amber")]).with_pages(
                PagedWindow {
                    loaded_from: NOW - DAY,
                    oldest: NOW - 9 * DAY,
                },
                HashMap::new(),
                move |_| seen.set(seen.get() + 1),
            );
            let view = view(paged);
            let catalog = &**view.catalog();

            // Past the visible window, but in memory: read.
            let current = place(0, 0);
            assert!(!(current.window..current.window + current.visible).contains(&240));
            assert!(current.readable(catalog, 0, 240));
            assert_eq!(lineup(&view, current, None).rows[0].title, "Amber");
            assert_eq!(requests.get(), 0);

            // A stored day outside the window: refused, not requested.
            let old = -5 * 24 * 60;
            let away = Place {
                cursor: old,
                ..place(0, 0)
            };
            assert!(!away.readable(catalog, 0, old));
            assert!(lineup(&view, away, None) == Lineup::default());
            assert_eq!(requests.get(), 0);
            // The same read without the guard does ask.
            let _ = catalog.program_at(0, old);
            assert_eq!(requests.get(), 1);
        });
    }
}
