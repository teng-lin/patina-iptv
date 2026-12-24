//! Where the play bar's controls sit and which of them a narrow bar moves
//! under More.
//!
//! Four separate decisions:
//!
//! - **Position** follows the function, the same on every device
//!   ([`GROUPS`]), in three clusters ([`Measures::place`]): at the leading
//!   edge sound and picture, then browsing (Guide last); the transport
//!   centered; at the trailing edge the playing program (Favorite first),
//!   then the ways to watch (multiview, a new window, picture in picture,
//!   AirPlay, Cast, the window's full screen), with More last. The room
//!   to spare lies between the clusters. In focus order Guide (Live games
//!   while a game plays) and Favorite still flank the transport (on a
//!   TV's live bar, Play/pause alone).
//! - **Availability** follows the platform and the viewer's preferences.
//!   The host offers controls that are available now and shown by
//!   [`Visibility`].
//! - **Priority** follows the input ([`Input::priority`]): what a TV
//!   remote, a mouse and keyboard, or a finger reaches for first stays in
//!   the row longest.
//! - **Fit** follows the width ([`arrange`]): every offered control shows
//!   when the row has room for all of them, and then More does not.
//!   Otherwise More takes a place and the lowest priorities go under it.
//!   No control goes under More while the row has room for it. AirPlay
//!   never goes under More: Apple's menu opens only from its own button.
//!   Beside Cast (a Mac) a row too narrow for it leaves it out; alone (an
//!   iPad, its only destination) it keeps its place after Play/pause.

use super::Control;

/// Sound and picture: set once, left at the leading edge.
pub const ADJUST: &[Control] = &[
    Control::Mute,
    Control::Volume,
    Control::Listen,
    Control::Picture,
    Control::Tracks,
];
/// Somewhere else to watch, ending the leading cluster. Live games (a
/// game playing only) comes after the guide.
pub const BROWSE: &[Control] = &[
    Control::Channels,
    Control::Search,
    Control::Guide,
    Control::LiveGames,
];
/// Playback, in the middle.
pub const TRANSPORT: &[Control] = &[
    Control::PreviousChannel,
    Control::Rewind,
    Control::PlayPause,
    Control::Forward,
    Control::NextChannel,
];
/// The playing program, opening the trailing cluster.
pub const PROGRAM: &[Control] = &[Control::Favorite, Control::Details, Control::Record];
/// Ways to watch, at the trailing edge, then the overflow.
pub const VIEW: &[Control] = &[
    Control::Multiview,
    Control::NewWindow,
    Control::Pip,
    Control::AirPlay,
    Control::Cast,
    Control::Fullscreen,
    Control::More,
];

/// The groups in their order across the bar.
pub const GROUPS: [&[Control]; 5] = [ADJUST, BROWSE, TRANSPORT, PROGRAM, VIEW];

/// Controls that show together or go under More together.
const PAIRS: [(Control, Control); 2] = [
    (Control::PreviousChannel, Control::NextChannel),
    (Control::Rewind, Control::Forward),
];

/// The optional play-bar buttons the viewer has chosen to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    pub picture: bool,
    pub search: bool,
    pub record: bool,
    pub multiview: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            picture: true,
            search: false,
            record: true,
            multiview: true,
        }
    }
}

impl Visibility {
    /// Whether a control can appear in the row or in More. The host still
    /// decides which of these controls are available during playback.
    /// Live games needs no switch of its own: the Sports setting covers it,
    /// and the host offers it only while a game plays.
    pub const fn shows(self, control: Control) -> bool {
        match control {
            Control::LiveGames => true,
            Control::Picture => self.picture,
            Control::Search => self.search,
            Control::Record => self.record,
            Control::Multiview => self.multiview,
            _ => true,
        }
    }
}

/// How the viewer works the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A TV's remote: each step away from Play/pause is a press.
    Dpad,
    /// A desktop's mouse and keyboard.
    Pointer,
    /// A tablet's or a phone's touch screen.
    Touch,
}

impl Input {
    /// Every row control, the one kept longest first.
    pub const fn priority(self) -> &'static [Control] {
        use Control::*;
        match self {
            Input::Dpad => &[
                PlayPause,
                Rewind,
                Forward,
                Guide,
                LiveGames,
                Favorite,
                Listen,
                Channels,
                Search,
                Details,
                Record,
                Multiview,
                Tracks,
                Pip,
                Picture,
                Mute,
                // A TV offers none of these today.
                PreviousChannel,
                NextChannel,
                Cast,
                AirPlay,
                Volume,
                Fullscreen,
                NewWindow,
            ],
            Input::Pointer => &[
                PlayPause,
                Rewind,
                Forward,
                Mute,
                Fullscreen,
                PreviousChannel,
                NextChannel,
                Guide,
                LiveGames,
                Favorite,
                Listen,
                Channels,
                Pip,
                Cast,
                AirPlay,
                Multiview,
                Search,
                // As wide as three buttons, the slider yields first among
                // the frequent ones: Mute stays, the level under More.
                Volume,
                Details,
                Tracks,
                Record,
                Picture,
                // Rarely used, and Ctrl+N or Cmd+N opens one too.
                NewWindow,
            ],
            Input::Touch => &[
                PlayPause,
                Rewind,
                Forward,
                PreviousChannel,
                NextChannel,
                Guide,
                LiveGames,
                Favorite,
                Listen,
                Cast,
                AirPlay,
                Pip,
                Multiview,
                Channels,
                Search,
                Details,
                Mute,
                Tracks,
                Picture,
                Record,
                // A touch device offers none of these today.
                Volume,
                Fullscreen,
                NewWindow,
            ],
        }
    }
}

/// The bar's measures (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    /// A button's side.
    pub button: f32,
    /// Extra width for the written Live games label.
    pub live_games_extra: f32,
    /// The volume slider's width.
    pub volume: f32,
    /// The gap between buttons of one group.
    pub button_gap: f32,
    /// The least gap between groups.
    pub group_gap: f32,
}

impl Measures {
    pub fn control(&self, control: Control) -> f32 {
        match control {
            Control::Volume => self.volume,
            Control::LiveGames => self.button + self.live_games_extra,
            _ => self.button,
        }
    }

    /// The width of `group`'s controls that are in `row`.
    pub fn group(&self, group: &[Control], row: &[Control]) -> f32 {
        let (count, width) = group
            .iter()
            .filter(|c| row.contains(c))
            .fold((0, 0.0), |(n, w), &c| (n + 1, w + self.control(c)));
        if count == 0 {
            0.0
        } else {
            width + self.button_gap * (count - 1) as f32
        }
    }

    /// The width of the bar's side made of `leading` and `trailing`, in
    /// the bar's order (the edge's group then the transport's neighbor
    /// before it; the transport's neighbor then the edge's group after it).
    pub fn side(&self, leading: &[Control], trailing: &[Control], row: &[Control]) -> f32 {
        let (a, b) = (self.group(leading, row), self.group(trailing, row));
        if a > 0.0 && b > 0.0 {
            a + self.group_gap + b
        } else {
            a + b
        }
    }

    /// The width `row` takes: its two sides around the transport, each a
    /// group gap from it.
    pub fn row(&self, row: &[Control]) -> f32 {
        self.side(ADJUST, BROWSE, row)
            + self.group(TRANSPORT, row)
            + self.side(PROGRAM, VIEW, row)
            + 2.0 * self.group_gap
    }

    /// Where each control of `row` starts in `available` points, in the
    /// bar's order: the leading cluster (sound and picture, then browsing)
    /// packed against the leading edge, the trailing one (the program,
    /// then the ways to watch) against the trailing edge, and the
    /// transport centered between equal sides. A side too wide for half
    /// the room keeps its own width and moves the transport toward the
    /// other only as far as it needs. The app's bar lays out the same way.
    pub fn place(&self, row: &[Control], available: f32) -> Vec<(Control, f32)> {
        let (leading, trailing) = (
            self.side(ADJUST, BROWSE, row),
            self.side(PROGRAM, VIEW, row),
        );
        let transport = self.group(TRANSPORT, row);
        let spare = available - transport - 2.0 * self.group_gap;
        let half = spare / 2.0;
        let leading_width = if leading > half {
            leading
        } else if trailing > half {
            (spare - trailing).max(leading)
        } else {
            half
        };
        let transport_at = leading_width + self.group_gap;
        let trailing_at = transport_at + transport + self.group_gap;
        let trailing_end = trailing_at + (spare - leading_width).max(trailing);
        let mut placed = Vec::with_capacity(row.len());
        let mut run = |groups: &[&[Control]], mut x: f32| {
            for group in groups {
                let mut any = false;
                for &c in group.iter().filter(|c| row.contains(c)) {
                    placed.push((c, x));
                    x += self.control(c) + self.button_gap;
                    any = true;
                }
                if any {
                    x += self.group_gap - self.button_gap;
                }
            }
        };
        run(&[ADJUST, BROWSE], 0.0);
        run(&[TRANSPORT], transport_at);
        run(&[PROGRAM, VIEW], trailing_end - trailing);
        placed
    }
}

/// The controls in the row, in the bar's order, and those under More, in
/// the same order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    pub row: Vec<Control>,
    pub more: Vec<Control>,
    /// Whether Live games in the row has a written label.
    pub label_live_games: bool,
}

fn in_bar_order(mut controls: Vec<Control>) -> Vec<Control> {
    let order = |c: &Control| GROUPS.iter().flat_map(|g| g.iter()).position(|x| x == c);
    controls.sort_by_key(order);
    controls
}

/// What `input` keeps longest now ([`Input::priority`]): Record now
/// last where it is secondary (Android's phones and tablets), and Cast
/// and AirPlay right after Play/pause while a cast session runs, which
/// they control.
pub fn ranking(input: Input, record_secondary: bool, casting: bool) -> Vec<Control> {
    let mut ranked = input.priority().to_vec();
    if record_secondary {
        ranked.retain(|c| *c != Control::Record);
        ranked.push(Control::Record);
    }
    if casting {
        ranked.retain(|c| !matches!(c, Control::Cast | Control::AirPlay));
        let at = ranked
            .iter()
            .position(|c| *c == Control::PlayPause)
            .map_or(0, |i| i + 1);
        ranked.splice(at..at, [Control::Cast, Control::AirPlay]);
    }
    ranked
}

/// Arranges `offered` (the controls the host offers now, More aside) in
/// `available` points, keeping those first in `priority` ([`ranking`])
/// longest.
pub fn arrange(
    offered: &[Control],
    priority: &[Control],
    measures: Measures,
    available: f32,
) -> Arrangement {
    let offered: Vec<_> = in_bar_order(
        offered
            .iter()
            .copied()
            .filter(|c| *c != Control::More && *c != Control::Timeline)
            .collect(),
    );
    if measures.row(&offered) <= available {
        return Arrangement {
            label_live_games: measures.live_games_extra > 0.0
                && offered.contains(&Control::LiveGames),
            row: offered,
            more: Vec::new(),
        };
    }
    let mut row = vec![Control::More];
    let partner = |c: Control| {
        PAIRS.iter().find_map(|&(a, b)| {
            if c == a {
                Some(b)
            } else if c == b {
                Some(a)
            } else {
                None
            }
        })
    };
    let mut ranked: Vec<_> = priority
        .iter()
        .copied()
        .chain(offered.iter().copied().filter(|c| !priority.contains(c)))
        .collect();
    // AirPlay alone (an iPad) is the only destination control and cannot go
    // under More: the row keeps room for it right after Play/pause.
    if offered.contains(&Control::AirPlay) && !offered.contains(&Control::Cast) {
        ranked.retain(|c| *c != Control::AirPlay);
        let at = ranked
            .iter()
            .position(|c| *c == Control::PlayPause)
            .map_or(0, |i| i + 1);
        ranked.insert(at, Control::AirPlay);
    }
    for control in ranked {
        if !offered.contains(&control) || row.contains(&control) {
            continue;
        }
        // A pair shows whole or goes under More whole.
        let mut add = vec![control];
        add.extend(partner(control).filter(|other| offered.contains(other)));
        let len = row.len();
        row.extend(add);
        if measures.row(&row) > available {
            row.truncate(len);
        }
    }
    // Apple's AirPlay menu cannot open from a list row.
    let more = offered
        .iter()
        .copied()
        .filter(|c| !row.contains(c) && *c != Control::AirPlay)
        .collect();
    Arrangement {
        label_live_games: measures.live_games_extra > 0.0 && row.contains(&Control::LiveGames),
        row: in_bar_order(row),
        more,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Control::*;

    const TOUCH: Measures = Measures {
        button: 44.0,
        live_games_extra: 0.0,
        volume: 96.0,
        button_gap: 2.0,
        group_gap: 6.0,
    };
    const TV: Measures = Measures {
        button: 48.0,
        ..TOUCH
    };
    const DESKTOP: Measures = Measures {
        button: 34.0,
        ..TOUCH
    };

    fn row_controls() -> Vec<Control> {
        GROUPS
            .iter()
            .flat_map(|g| g.iter().copied())
            .filter(|c| *c != More)
            .collect()
    }

    #[test]
    fn every_input_ranks_every_row_control_once() {
        for input in [Input::Dpad, Input::Pointer, Input::Touch] {
            let list = input.priority();
            let mut sorted = list.to_vec();
            sorted.sort_by_key(|c| format!("{c:?}"));
            sorted.dedup();
            assert_eq!(sorted.len(), list.len(), "{input:?} repeats a control");
            for c in row_controls() {
                assert!(list.contains(&c), "{input:?} leaves out {c:?}");
            }
            assert!(!list.contains(&More), "{input:?}: More is not ranked");
        }
    }

    /// The gap after `a` up to `b` in `placed`.
    fn gap(m: Measures, placed: &[(Control, f32)], a: Control, b: Control) -> f32 {
        let at = |c| placed.iter().find(|(x, _)| *x == c).expect("placed").1;
        at(b) - (at(a) + m.control(a))
    }

    fn assert_clusters(m: Measures, offered: &[Control], input: Input, available: f32) {
        let got = arrange(offered, input.priority(), m, available);
        assert!(got.more.is_empty(), "{input:?}: {got:?}");
        let placed = m.place(&got.row, available);
        let order: Vec<_> = placed.iter().map(|(c, _)| *c).collect();
        assert_eq!(order, got.row, "{input:?}: the bar's order");
        // The leading cluster starts at the edge, the trailing one ends at
        // the other, each packed: one group gap between its groups.
        assert_eq!(placed[0].1, 0.0, "{input:?}");
        let (last, at) = *placed.last().unwrap();
        assert!((at + m.control(last) - available).abs() < 0.01, "{input:?}");
        let has = |c| got.row.contains(&c);
        let adjust = ADJUST.iter().rev().copied().find(|c| has(*c));
        let browse = BROWSE.iter().copied().find(|c| has(*c));
        if let (Some(a), Some(b)) = (adjust, browse) {
            assert_eq!(
                gap(m, &placed, a, b),
                m.group_gap,
                "{input:?}: {a:?}, {b:?}"
            );
        }
        let program = PROGRAM.iter().rev().copied().find(|c| has(*c));
        let view = VIEW.iter().copied().find(|c| has(*c));
        if let (Some(a), Some(b)) = (program, view) {
            assert_eq!(
                gap(m, &placed, a, b),
                m.group_gap,
                "{input:?}: {a:?}, {b:?}"
            );
        }
        // The transport is centered, the room to spare around it.
        let first = TRANSPORT.iter().copied().find(|c| has(*c)).unwrap();
        let start = placed.iter().find(|(c, _)| *c == first).unwrap().1;
        let middle = start + m.group(TRANSPORT, &got.row) / 2.0;
        assert!(
            (middle - available / 2.0).abs() < 0.01,
            "{input:?}: {middle}"
        );
        if let Some(b) = BROWSE.iter().rev().copied().find(|c| has(*c)) {
            assert!(gap(m, &placed, b, first) > m.group_gap, "{input:?}");
        }
    }

    #[test]
    fn every_device_aligns_three_clusters_around_a_centered_transport() {
        // A TV's live bar (1080p, 960 points).
        let tv = [
            Mute, Picture, Tracks, Channels, Guide, PlayPause, Favorite, Details, Record,
            Multiview, Pip,
        ];
        assert_clusters(TV, &tv, Input::Dpad, 892.0);
        // An Android tablet on its side, and an iPad, whose way to cast
        // is AirPlay.
        let tablet = [
            Mute,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            Pip,
            Cast,
        ];
        assert_clusters(TOUCH, &tablet, Input::Touch, 1134.0);
        let ipad = tablet.map(|c| if c == Cast { AirPlay } else { c });
        assert_clusters(TOUCH, &ipad, Input::Touch, 1134.0);
        // A phone on its side, catch-up's whole transport.
        let phone = [
            Mute, Picture, Channels, Guide, Rewind, PlayPause, Forward, Favorite, Details,
            Multiview, Pip,
        ];
        assert_clusters(TOUCH, &phone, Input::Touch, 748.0);
        // A wide macOS window, with AirPlay beside Cast.
        let desktop = [
            Mute,
            Volume,
            Listen,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            Rewind,
            PlayPause,
            Forward,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            NewWindow,
            Pip,
            AirPlay,
            Cast,
            Fullscreen,
        ];
        assert_clusters(DESKTOP, &desktop, Input::Pointer, 1212.0);
    }

    #[test]
    fn a_side_too_wide_for_half_the_bar_packs_and_moves_the_transport() {
        let offered = [
            Mute, Volume, Picture, Tracks, Channels, Guide, PlayPause, Pip,
        ];
        let m = DESKTOP;
        let exact = m.row(&offered);
        let got = arrange(&offered, Input::Pointer.priority(), m, exact + 20.0);
        assert!(got.more.is_empty());
        let placed = m.place(&got.row, exact + 20.0);
        // The heavy leading side keeps its width; the spare room goes to
        // the trailing side, Picture in picture still at the edge.
        assert_eq!(gap(m, &placed, Guide, PlayPause), m.group_gap);
        assert_eq!(gap(m, &placed, PlayPause, Pip), m.group_gap + 20.0);
        // With no room to spare the clusters close up.
        let placed = m.place(&got.row, exact);
        assert_eq!(gap(m, &placed, Guide, PlayPause), m.group_gap);
        assert_eq!(gap(m, &placed, PlayPause, Pip), m.group_gap);
    }

    #[test]
    fn guide_and_favorite_flank_the_transport() {
        let tv = [
            Mute, Picture, Channels, Search, Guide, PlayPause, Favorite, Details,
        ];
        let row = arrange(&tv, Input::Dpad.priority(), TV, 892.0).row;
        let play = row.iter().position(|c| *c == PlayPause).unwrap();
        assert_eq!(
            &row[play - 3..=play + 1],
            &[Channels, Search, Guide, PlayPause, Favorite]
        );
        // While a game plays, Live games ends the browsing group: one
        // press Left from Play/pause on a TV.
        let game = [
            Mute, Picture, Channels, Guide, LiveGames, PlayPause, Favorite, Details,
        ];
        let row = arrange(&game, Input::Dpad.priority(), TV, 892.0).row;
        let play = row.iter().position(|c| *c == PlayPause).unwrap();
        assert_eq!(
            &row[play - 3..=play + 1],
            &[Channels, Guide, LiveGames, PlayPause, Favorite]
        );
    }

    #[test]
    fn hiding_buttons_reclaims_room_on_tv_phone_tablet_and_desktop() {
        let visibility = Visibility {
            picture: false,
            search: true,
            record: false,
            multiview: false,
        };
        let tablet = Measures {
            button: 48.0,
            ..TOUCH
        };
        for (form, input, measures, extras) in [
            ("TV", Input::Dpad, TV, &[][..]),
            (
                "phone",
                Input::Touch,
                TOUCH,
                &[PreviousChannel, NextChannel, Cast],
            ),
            (
                "tablet",
                Input::Touch,
                tablet,
                &[PreviousChannel, NextChannel, Pip, Cast],
            ),
            (
                "desktop",
                Input::Pointer,
                DESKTOP,
                &[Volume, Pip, Fullscreen],
            ),
        ] {
            let all = in_bar_order(
                [
                    Mute, Picture, Tracks, Channels, Search, Guide, PlayPause, Favorite, Record,
                    Multiview,
                ]
                .into_iter()
                .chain(extras.iter().copied())
                .collect(),
            );
            let offered: Vec<_> = all
                .iter()
                .copied()
                .filter(|&c| visibility.shows(c))
                .collect();
            let room = measures.row(&offered);
            let priority = input.priority();
            assert!(
                arrange(&all, priority, measures, room).row.contains(&More),
                "{form}"
            );
            let full = arrange(&offered, priority, measures, room);
            assert_eq!(full.row, offered, "{form}");
            assert!(full.more.is_empty(), "{form}");

            let narrow = arrange(
                &offered,
                priority,
                measures,
                measures.row(&[Guide, PlayPause, More]),
            );
            assert!(narrow.row.contains(&More), "{form}");
            assert!(narrow.more.contains(&Search), "{form}: {narrow:?}");
            for hidden in [Picture, Record, Multiview] {
                assert!(
                    !narrow.row.contains(&hidden) && !narrow.more.contains(&hidden),
                    "{form}: {hidden:?}"
                );
            }
        }
    }

    #[test]
    fn a_tv_shows_its_whole_row_ordered_by_function() {
        // A 1080p TV (960 points, 48-point buttons): no More.
        let offered = [
            Mute, Picture, Channels, Guide, PlayPause, Favorite, Details, Record, Multiview, Pip,
        ];
        let got = arrange(&offered, Input::Dpad.priority(), TV, 892.0);
        assert_eq!(got.row, offered.to_vec());
        assert!(got.more.is_empty());
    }

    #[test]
    fn a_phone_on_its_side_shows_every_control_it_has_room_for() {
        // 792 points across: Cast, Multiview and Record show directly.
        let offered = [
            Mute,
            Picture,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            Pip,
            Cast,
        ];
        let got = arrange(&offered, Input::Touch.priority(), TOUCH, 748.0);
        assert_eq!(got.row, offered.to_vec());
        assert!(got.more.is_empty());
        assert_eq!(TOUCH.row(&got.row), 612.0);
    }

    #[test]
    fn a_short_touch_row_gives_up_record_and_display_before_ways_to_watch() {
        let offered = [
            Mute,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            Pip,
            Cast,
        ];
        let got = arrange(&offered, Input::Touch.priority(), TOUCH, 652.0);
        assert_eq!(got.more, vec![Picture, Record]);
        assert_eq!(*got.row.last().unwrap(), More);
        for kept in [Cast, Multiview, Pip, PreviousChannel, NextChannel] {
            assert!(got.row.contains(&kept), "{kept:?}");
        }
        assert!(TOUCH.row(&got.row) <= 652.0);
    }

    #[test]
    fn pairs_show_whole_or_go_under_more_together() {
        let offered = [
            Mute,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Pip,
        ];
        // Room for More, Play/pause and two more buttons only.
        let got = arrange(&offered, Input::Touch.priority(), TOUCH, 4.0 * 44.0 + 40.0);
        assert_eq!(
            got.row.contains(&PreviousChannel),
            got.row.contains(&NextChannel)
        );
        assert!(got.row.contains(&PlayPause) && got.row.contains(&More));
        // A control whose partner is not offered ranks alone.
        let got = arrange(
            &[Mute, Rewind, PlayPause, Favorite, Pip],
            Input::Touch.priority(),
            TOUCH,
            3.0 * 44.0 + 2.0 + 12.0 + 6.0,
        );
        assert_eq!(got.row, vec![Rewind, PlayPause, More]);
    }

    #[test]
    fn a_narrow_desktop_window_keeps_sound_and_full_screen() {
        let offered = [
            Mute,
            Volume,
            Picture,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            Pip,
            Cast,
            Fullscreen,
        ];
        let wide = arrange(&offered, Input::Pointer.priority(), DESKTOP, 1212.0);
        assert!(wide.more.is_empty());
        let narrow = arrange(&offered, Input::Pointer.priority(), DESKTOP, 572.0);
        for kept in [
            Mute,
            Volume,
            Fullscreen,
            PlayPause,
            PreviousChannel,
            NextChannel,
        ] {
            assert!(narrow.row.contains(&kept), "{kept:?}");
        }
        assert_eq!(narrow.more, vec![Picture, Details, Record]);
        assert!(DESKTOP.row(&narrow.row) <= 572.0);
    }

    #[test]
    fn secondary_record_goes_under_more_before_lower_ranked_controls() {
        // A TV's remote ranks Record above Multiview, Display and Mute; as
        // secondary, Record goes under More before them.
        let offered = [Mute, Picture, Guide, PlayPause, Favorite, Record, Multiview];
        let room = TV.row(&offered) - 1.0;
        let plain = arrange(&offered, &ranking(Input::Dpad, false, false), TV, room);
        assert!(plain.row.contains(&Record), "{plain:?}");
        let secondary = arrange(&offered, &ranking(Input::Dpad, true, false), TV, room);
        assert!(secondary.more.contains(&Record), "{secondary:?}");
        assert!(secondary.row.contains(&Multiview), "{secondary:?}");
    }

    #[test]
    fn a_cast_session_keeps_cast_beside_play() {
        for input in [Input::Dpad, Input::Pointer, Input::Touch] {
            let ranked = ranking(input, false, true);
            assert_eq!(&ranked[..2], &[PlayPause, Cast], "{input:?}");
            assert_eq!(ranked.len(), input.priority().len());
        }
        let offered = [
            Mute,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Cast,
        ];
        let room = TOUCH.row(&[PlayPause, Cast, More]);
        let got = arrange(&offered, &ranking(Input::Touch, false, true), TOUCH, room);
        assert_eq!(got.row, vec![PlayPause, Cast, More]);
    }

    #[test]
    fn airplay_sits_beside_cast_and_never_goes_under_more() {
        let offered = [Mute, PlayPause, Favorite, Pip, AirPlay, Cast, Fullscreen];
        let wide = arrange(&offered, Input::Pointer.priority(), DESKTOP, 1212.0);
        assert_eq!(wide.row, offered.to_vec());
        let cast = wide.row.iter().position(|c| *c == Cast).unwrap();
        assert_eq!(wide.row[cast - 1], AirPlay);
        // Too narrow for every control: AirPlay is left out, never listed.
        for room in [100.0, 160.0, 200.0, 240.0] {
            let narrow = arrange(&offered, Input::Pointer.priority(), DESKTOP, room);
            assert!(!narrow.more.contains(&AirPlay), "{room}: {narrow:?}");
            assert!(DESKTOP.row(&narrow.row) <= room, "{room}: {narrow:?}");
        }
        // A cast session keeps both destinations beside Play/pause.
        let ranked = ranking(Input::Pointer, false, true);
        assert_eq!(&ranked[..3], &[PlayPause, Cast, AirPlay]);
        let room = DESKTOP.row(&[PlayPause, AirPlay, Cast, More]);
        let got = arrange(&offered, &ranked, DESKTOP, room);
        assert_eq!(got.row, vec![PlayPause, AirPlay, Cast, More]);
    }

    #[test]
    fn an_ipad_keeps_airplay_as_its_destination_control() {
        // An iPad offers AirPlay without Cast; it ranks with Cast's place.
        let offered = [
            Mute,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Multiview,
            Pip,
            AirPlay,
        ];
        let wide = arrange(&offered, Input::Touch.priority(), TOUCH, 1100.0);
        assert_eq!(wide.row, offered.to_vec());
        assert_eq!(wide.row.last(), Some(&AirPlay));
        // A Slide Over window: AirPlay stays ahead of Pip and Multiview.
        let room = TOUCH.row(&[
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            AirPlay,
            More,
        ]);
        let narrow = arrange(&offered, Input::Touch.priority(), TOUCH, room);
        assert!(narrow.row.contains(&AirPlay), "{narrow:?}");
        assert!(narrow.more.contains(&Pip), "{narrow:?}");
        // Narrower still, it keeps its place beside Play/pause (never
        // under More): the narrowest iPad window, 320 points (276 for the
        // row) with 48-point targets, and narrower.
        let ipad = Measures {
            button: 48.0,
            ..TOUCH
        };
        for room in [
            276.0,
            4.0 * 44.0 + 20.0,
            ipad.row(&[PlayPause, AirPlay, More]),
        ] {
            let tight = arrange(&offered, Input::Touch.priority(), ipad, room);
            assert!(tight.row.contains(&AirPlay), "{room}: {tight:?}");
            assert!(tight.row.contains(&PlayPause), "{room}: {tight:?}");
            assert!(!tight.more.contains(&AirPlay), "{room}: {tight:?}");
            assert!(ipad.row(&tight.row) <= room, "{room}: {tight:?}");
        }
        // While AirPlay plays it stays beside Play/pause.
        let ranked = ranking(Input::Touch, false, true);
        assert_eq!(&ranked[..3], &[PlayPause, Cast, AirPlay]);
        let room = TOUCH.row(&[PlayPause, AirPlay, More]);
        let got = arrange(&offered, &ranked, TOUCH, room);
        assert_eq!(got.row, vec![PlayPause, AirPlay, More]);
    }

    #[test]
    fn an_upright_tablet_keeps_multiview_and_pip_in_the_row() {
        // A tablet's bar: 48-point buttons, 24-point margins and 10-point
        // padding at each side (`play_bar.rs`).
        const TABLET: Measures = Measures {
            button: 48.0,
            ..TOUCH
        };
        let room = |width: f32| width - 2.0 * (24.0 + 10.0);
        // Everything a touch tablet can offer at once: an Android
        // tablet's Record and Cast, an iPad's AirPlay and Cast, and
        // catch-up's whole transport.
        let android = [
            Mute,
            Listen,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            Rewind,
            PlayPause,
            Forward,
            NextChannel,
            Favorite,
            Details,
            Record,
            Multiview,
            Pip,
            Cast,
        ];
        let ipad = [
            Mute,
            Listen,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            Rewind,
            PlayPause,
            Forward,
            NextChannel,
            Favorite,
            Details,
            Multiview,
            Pip,
            AirPlay,
            Cast,
        ];
        // An iPad mini, an iPad (10th generation) and an iPad Air or Pro
        // upright; an Android tablet upright (800 dp).
        for (offered, width, record_secondary) in [
            (&ipad[..], 744.0, false),
            (&ipad[..], 820.0, false),
            (&ipad[..], 834.0, false),
            (&android[..], 800.0, true),
        ] {
            let ranked = ranking(Input::Touch, record_secondary, false);
            let got = arrange(offered, &ranked, TABLET, room(width));
            for kept in [Multiview, Pip, PlayPause, Guide, Favorite] {
                assert!(got.row.contains(&kept), "{width}: {kept:?} in {got:?}");
            }
            assert!(TABLET.row(&got.row) <= room(width), "{width}: {got:?}");
        }
        // The live bar most tablets show (no catch-up transport, no
        // second sound) holds every control on an iPad upright, More left
        // out; an iPad mini's moves the display controls under it.
        let live = [
            Mute,
            Picture,
            Tracks,
            Channels,
            Guide,
            PreviousChannel,
            PlayPause,
            NextChannel,
            Favorite,
            Details,
            Multiview,
            Pip,
            AirPlay,
            Cast,
        ];
        let got = arrange(&live, Input::Touch.priority(), TABLET, room(820.0));
        assert!(got.more.is_empty(), "{got:?}");
        let got = arrange(&live, Input::Touch.priority(), TABLET, room(744.0));
        assert_eq!(got.more, vec![Picture, Tracks]);
        assert!(got.row.contains(&Multiview) && got.row.contains(&Pip));
    }

    #[test]
    fn more_lists_in_the_bars_order() {
        let offered = row_controls();
        let got = arrange(&offered, Input::Touch.priority(), TOUCH, 300.0);
        let order = in_bar_order(got.more.clone());
        assert_eq!(got.more, order);
        assert!(got.row.contains(&More));
    }
}
