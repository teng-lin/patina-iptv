//! The info card (logo, number and name, stream badges, program, its one
//! time line, next program, and where the host reports its display the
//! stream's frame rate beside the display's refresh rate) and the compact banner a channel change
//! shows (number and name, program, progress). The time line is the
//! program's progress live and the seek bar in a replay
//! (`iptv_presentation::panels::Line`): the card owns it, nothing else draws one.
//! A game (Sports) adds to both: the matchup as the title, its state, the
//! channel and how sure Patina is that it shows the game.

use crate::kit::playback_schedule::PlaybackSchedule;
use iptv_core::guide::{Airing, Listing, Program};
use iptv_core::sports::leagues::GameNoun;
use iptv_presentation::panels::Line;
use iptv_presentation::player_info::{badges, minutes_left, rates};
use nsh_core::prelude::*;

use super::WHITE;
use crate::kit::clock::hms;
use crate::kit::content_image::no_logo;
use crate::kit::facts::Kit;
use crate::kit::fonts::{OSD_BADGE, OSD_DETAIL, OSD_TEXT, OSD_TITLE};
use crate::stores::panels::{PanelGame, PanelsStore};
use crate::theme::{RADIUS, RADIUS_LARGE, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::wiring::schedule_clock::clock;
use crate::{Playback, tint};
use iptv_presentation::sports::watching::{GameState, Sure};

const LOGO_W: f32 = 112.0;
const LOGO_H: f32 = 63.0;

fn secondary() -> Rgba {
    tint(WHITE, TEXT_SECONDARY_ALPHA)
}

/// The group the playing channel is in (groups start in ascending order).
pub(super) fn group_of(store: PanelsStore, channel: usize) -> String {
    let s = (store.hooks().catalog)();
    iptv_core::lists::group_of(&*s, channel).map_or_else(String::new, |g| {
        crate::kit::listing_labels::group(s.group_label(g))
    })
}

/// The channel's logo address (imported channels with an http(s) logo).
fn logo(store: PanelsStore, channel: usize) -> Option<String> {
    crate::kit::content_image::channel_logo(&*(store.hooks().catalog)(), channel)
}

/// The program on screen: live now, or the replayed one.
fn program(store: PanelsStore) -> (usize, Program) {
    let hooks = store.hooks();
    (hooks.guide_data)();
    // A zap waiting to tune: the channel it goes to, on air now.
    if let Some(channel) = (hooks.pending_channel)() {
        let now = (hooks.focus_now)();
        return (channel, (hooks.catalog)().program_at(channel, now));
    }
    let channel = (hooks.playing_channel)().unwrap_or(0);
    let program =
        (hooks.playback_kind)().program(&*(hooks.catalog)(), channel, || (hooks.focus_now)());
    (channel, program)
}

fn current_listing(store: PanelsStore) -> Option<Listing> {
    let hooks = store.hooks();
    let (channel, cell) = program(store);
    let playback = if (hooks.pending_channel)().is_some() {
        Playback::Live
    } else {
        (hooks.playback_kind)()
    };
    playback.listing(&*(hooks.catalog)(), channel, cell)
}

/// How far the program on screen is, 0–1: where the archive plays (or
/// the seek being chosen), else now in the live program.
fn progress(store: PanelsStore) -> f32 {
    let hooks = store.hooks();
    if let Some((at, length)) = (hooks.seek_elapsed)() {
        return if length > 0 {
            at as f32 / length as f32
        } else {
            0.0
        };
    }
    let (_, p) = program(store);
    let now = (hooks.focus_now)();
    if p.airing(now) == Airing::Live {
        p.progress(now)
    } else {
        0.0
    }
}

/// The one time line's kind now.
fn line_kind(store: PanelsStore) -> Line {
    let hooks = store.hooks();
    let replay = (hooks.replay_controls)();
    store
        .panels_snapshot()
        .line(replay)
        .unwrap_or(if replay { Line::Seek } else { Line::Progress })
}

/// Its ends: live, the program's times and the minutes left; in a
/// replay, the position (⇢ while a seek is chosen) and the length.
fn ends(store: PanelsStore) -> (String, String) {
    let hooks = store.hooks();
    match (line_kind(store), (hooks.seek_elapsed)()) {
        (Line::Seek, Some((at, length))) => {
            let seeking = if (hooks.seek_target_active)() {
                "⇢ "
            } else {
                ""
            };
            (
                format!("{seeking}{}", hms(at)),
                if length > 0 {
                    hms(length)
                } else {
                    "–:––".into()
                },
            )
        }
        _ => {
            let (_, p) = program(store);
            let at = (hooks.focus_now)();
            let left =
                minutes_left(crate::kit::i18n::language(), p.start, p.end, at).unwrap_or_default();
            (format!("{}–{}", clock(p.start), clock(p.end)), left)
        }
    }
}

/// The time line: a track with the program's progress; a replay's seek
/// bar has a dot where it plays.
pub(super) fn time_line(store: PanelsStore, kit: Kit) -> View {
    let style = crate::kit::presentation::finish();
    let accent = move || kit.with_theme(|t| rgb(style.accent(t.accent.light)));
    let dot = move || line_kind(store) == Line::Seek;
    let labels = computed(move || ends(store));
    let position = computed(move || progress(store));
    view()
        .test_id("player-time-line")
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(
            text(move || labels.with(|pair| pair.0.clone()))
                .text_size(px(OSD_DETAIL))
                .text_color(rgb(WHITE)),
        )
        .child(
            view()
                .flex_1()
                .h(px(12.0))
                .justify_center()
                .child(
                    view()
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(tint(WHITE, RESTING_ALPHA * 2))
                        .child(
                            view()
                                .h_full()
                                .rounded(px(2.0))
                                .w(move || percentage(position.get()))
                                .bg(accent),
                        ),
                )
                .child(when(dot, move || {
                    view()
                        .absolute()
                        .top(px(0.0))
                        .left(move || percentage(position.get()))
                        .ml(px(-6.0))
                        .w(px(12.0))
                        .h(px(12.0))
                        .rounded(px(6.0))
                        .bg(rgb(WHITE))
                })),
        )
        .child(
            text(move || labels.with(|pair| pair.1.clone()))
                .text_size(px(OSD_DETAIL))
                .text_color(secondary()),
        )
}

fn number_and_name(store: PanelsStore, channel: usize, game_channel: Option<&str>) -> String {
    let hooks = store.hooks();
    if let Some((_, ch_name)) = (hooks.recorded_info)() {
        return ch_name;
    }
    // As in the guide: its place in the list on screen.
    let name = (hooks.channel_name)(channel);
    let number = (hooks.channel_number)(channel);
    let privacy = (store.hooks().score_privacy)();
    if let Some(label) = game_channel {
        return crate::kit::listing_labels::playback_channel(number, &name, Some(label), privacy);
    }
    crate::kit::listing_labels::channel_label(&name, number, privacy)
}

fn panel_replay(store: PanelsStore) -> Option<crate::kit::listing_labels::ReplayLabels> {
    let hooks = store.hooks();
    if (hooks.pending_channel)().is_some_and(|pending| (hooks.playing_channel)() != Some(pending)) {
        return None;
    }
    (hooks.replay_labels)()
}

fn panel_game(store: PanelsStore) -> Option<PanelGame> {
    let hooks = store.hooks();
    if let Some(pending) = (hooks.pending_channel)()
        && (hooks.playing_channel)() != Some(pending)
    {
        return None;
    }
    (hooks.game)()
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct PlayerInfoHeader {
    pub channel: String,
    pub channel_lines: u32,
    pub title: String,
    pub title_lines: u32,
    pub game: Option<String>,
    pub kickoff: Option<String>,
    pub badges: Vec<String>,
    pub show_badges: bool,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct PlayerInfoFooter {
    pub next: Option<String>,
    pub rates: Option<String>,
}

/// Read-only copy from the window's Panels store. The logo loader and the
/// transport-driven timeline stay in the native card between these sections.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, JsObject)]
pub struct PlayerInfoFrame {
    pub header: Option<PlayerInfoHeader>,
    pub footer: Option<PlayerInfoFooter>,
    pub detail_size: f32,
    pub title_size: f32,
    pub badge_size: f32,
}

#[cfg(feature = "mixed-screens")]
impl PlayerInfoFrame {
    fn new(header: Option<PlayerInfoHeader>, footer: Option<PlayerInfoFooter>) -> Self {
        Self {
            header,
            footer,
            detail_size: OSD_DETAIL,
            title_size: OSD_TITLE,
            badge_size: OSD_BADGE,
        }
    }
}

/// Approved display strings only. A game has a status even when its wording
/// is empty. The native card owns the timeline, remote hints and lifetime.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, JsObject)]
pub struct PlayerBannerFrame {
    pub channel: String,
    pub title: String,
    pub game_status: Option<String>,
    pub text_size: f32,
    pub detail_size: f32,
}

/// Read-only VOD or recording card. The sibling quick actions keep their
/// existing player identity, focus and command validation.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq, JsObject)]
pub struct MediaInfoFrame {
    pub title: String,
    pub channel: Option<String>,
    pub start_label: String,
    pub end_label: String,
    pub progress: f32,
    pub seek: bool,
    pub scale: f32,
    pub title_size: f32,
    pub channel_size: f32,
    pub time_size: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct InfoBody {
    #[cfg(feature = "mixed-screens")]
    renderer: Option<Prop<Option<Renderer<PlayerInfoFrame>>>>,
    #[cfg(feature = "mixed-screens")]
    banner_renderer: Option<Prop<Option<Renderer<PlayerBannerFrame>>>>,
    #[cfg(feature = "mixed-screens")]
    media_renderer: Option<Prop<Option<Renderer<MediaInfoFrame>>>>,
    #[cfg(feature = "mixed-screens")]
    pub(super) chrome_renderer: Option<Prop<Option<Renderer<super::PlayerChromeFrame>>>>,
    #[cfg(feature = "mixed-screens")]
    pub(super) surface: usize,
}

impl InfoBody {
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn mixed(
        surface: usize,
        renderer: Prop<Option<Renderer<PlayerInfoFrame>>>,
        banner_renderer: Prop<Option<Renderer<PlayerBannerFrame>>>,
        media_renderer: Prop<Option<Renderer<MediaInfoFrame>>>,
        chrome_renderer: Prop<Option<Renderer<super::PlayerChromeFrame>>>,
    ) -> Self {
        Self {
            renderer: Some(renderer),
            banner_renderer: Some(banner_renderer),
            media_renderer: Some(media_renderer),
            chrome_renderer: Some(chrome_renderer),
            surface,
        }
    }

    #[cfg(feature = "mixed-screens")]
    pub(super) fn place<T: JsValue + Clone + PartialEq + 'static>(
        self,
        renderer: Option<Prop<Option<Renderer<T>>>>,
        part: &'static str,
        frame: impl Fn() -> Option<T> + Copy + 'static,
        native: impl Fn() -> View + 'static,
    ) -> AnyElement {
        let Some(renderer) = renderer else {
            return native().into_element();
        };
        when(
            move || renderer.get().is_some(),
            move || {
                let key = format!("player-info:{part}:{}", self.surface);
                dynamic(move || {
                    let render = renderer.get()?;
                    Some(
                        render
                            .render(key.clone(), frame()?)
                            .pointer_events(PointerEvents::None),
                    )
                })
            },
        )
        .otherwise(native)
        .into_element()
    }

    fn header(self, copy: Memo<PlayerInfoHeader>) -> AnyElement {
        #[cfg(all(patina_embedded_ui, not(test)))]
        let fallback = || crate::kit::renderer_alert(|| false).pointer_events(PointerEvents::None);
        #[cfg(any(test, not(patina_embedded_ui)))]
        let fallback = move || native_header(copy);
        #[cfg(feature = "mixed-screens")]
        {
            self.place(
                self.renderer,
                "header",
                move || Some(PlayerInfoFrame::new(Some(copy.get()), None)),
                fallback,
            )
        }
        #[cfg(not(feature = "mixed-screens"))]
        {
            fallback().into_element()
        }
    }

    fn footer(self, copy: Memo<PlayerInfoFooter>) -> AnyElement {
        // The header already reports a missing renderer for both sections.
        #[cfg(all(patina_embedded_ui, not(test)))]
        let fallback = view;
        #[cfg(any(test, not(patina_embedded_ui)))]
        let fallback = move || native_footer(copy);
        #[cfg(feature = "mixed-screens")]
        {
            self.place(
                self.renderer,
                "footer",
                move || Some(PlayerInfoFrame::new(None, Some(copy.get()))),
                fallback,
            )
        }
        #[cfg(not(feature = "mixed-screens"))]
        {
            fallback().into_element()
        }
    }
}

/// Read both labels together so a retune cannot reuse a previous channel.
/// None retires the media renderer when the player returns to a live source.
fn media_labels(store: PanelsStore) -> Option<(String, Option<String>)> {
    let hooks = store.hooks();
    let recording = (hooks.recorded_info)();
    if recording.is_none() && (hooks.playing_kind)() != crate::PlayingKind::Vod {
        return None;
    }
    let (title, channel) = recording.unzip();
    Some(((hooks.vod_title)().or(title).unwrap_or_default(), channel))
}

pub(super) fn media_card(store: PanelsStore, kit: Kit, body: InfoBody) -> AnyElement {
    use crate::kit::{scale::Scale, ui_kit};

    let size = Scale::new();
    let labels = computed(move || media_labels(store));
    let native = move || {
        ui_kit::dialog_card_kit(kit, size, 620.0)
            .child(ui_kit::title(size, move || {
                labels.with(|pair| {
                    pair.as_ref()
                        .map(|(title, _)| title.clone())
                        .unwrap_or_default()
                })
            }))
            .child(ui_kit::body(size, move || {
                labels.with(|pair| {
                    pair.as_ref()
                        .and_then(|(_, channel)| channel.clone())
                        .unwrap_or_default()
                })
            }))
            .child(time_line(store, kit))
    };
    #[cfg(feature = "mixed-screens")]
    {
        use crate::kit::fonts::{LIST_SECONDARY, TITLE};

        body.place(
            body.media_renderer,
            "media",
            move || {
                let (title, channel) = labels.get()?;
                let (start_label, end_label) = ends(store);
                Some(MediaInfoFrame {
                    title,
                    channel,
                    start_label,
                    end_label,
                    progress: progress(store).clamp(0.0, 1.0),
                    seek: line_kind(store) == Line::Seek,
                    scale: size.get(),
                    title_size: size.text_px(TITLE).0,
                    channel_size: size.text_px(LIST_SECONDARY).0,
                    time_size: OSD_DETAIL,
                })
            },
            native,
        )
    }
    #[cfg(not(feature = "mixed-screens"))]
    {
        let _ = body;
        native().into_element()
    }
}

fn kickoff_line(store: PanelsStore, kickoff: i64) -> String {
    let start = crate::kit::clock::label(kickoff, crate::kit::clock::wall_unix());
    (store.hooks().replay_labels)()
        .and_then(|replay| replay.league)
        .map(|league| crate::kit::sports_words::StartWording::for_league(&league))
        .filter(|wording| *wording == crate::kit::sports_words::StartWording::MatchKickoff)
        .map_or_else(
            || format!("{} · {start}", crate::kit::i18n::tr("Start time")),
            |wording| wording.header_time(start.clone()),
        )
}

fn header_copy(
    store: PanelsStore,
    game: Memo<Option<PanelGame>>,
    replay: Memo<Option<crate::kit::listing_labels::ReplayLabels>>,
    kickoff: Memo<Option<i64>>,
) -> PlayerInfoHeader {
    let hooks = store.hooks();
    let channel = program(store).0;
    let game = game.get();
    let replay = replay.get();
    let label = game
        .as_ref()
        .map(|game| game.fixture.channel.as_str())
        .or_else(|| replay.as_ref().map(|replay| replay.channel.as_str()));
    let title = if let Some(game) = &game {
        game.fixture.title.clone()
    } else {
        (hooks.recorded_info)()
            .map(|(title, _)| title)
            .unwrap_or_else(|| {
                let listing = current_listing(store);
                match &replay {
                    Some(replay) => replay.listing(listing),
                    None => crate::kit::listing_labels::listing_with_privacy(
                        listing,
                        false,
                        (hooks.score_privacy)(),
                    ),
                }
            })
    };
    let kickoff = kickoff.get().map(|kickoff| kickoff_line(store, kickoff));
    let mut format = (hooks.stream_format)();
    // On Sports cards report fps only once, in the rates line when present.
    if game.is_some() && rates_line(store).is_some() {
        format.fps = 0.0;
    }
    let mut badges = badges(&format);
    badges.resize(3, String::new());
    PlayerInfoHeader {
        channel: number_and_name(store, channel, label),
        channel_lines: if game.is_some() { 2 } else { 1 },
        title,
        title_lines: if game.is_some() || kickoff.is_some() {
            2
        } else {
            1
        },
        game: game.as_ref().map(game_status),
        kickoff,
        badges,
        show_badges: (hooks.playing_channel)().is_some(),
    }
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_header(copy: Memo<PlayerInfoHeader>) -> View {
    view()
        .gap(px(5.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(move || copy.with(|header| header.channel.clone()))
                        .test_id("player-card-channel")
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(move || copy.with(|header| header.channel_lines))
                        .text_size(px(OSD_DETAIL))
                        .text_color(secondary()),
                )
                .children((0..3).map(move |index| badge(copy, index))),
        )
        .child(
            text(move || copy.with(|header| header.title.clone()))
                .test_id("player-card-title")
                .number_of_lines(move || copy.with(|header| header.title_lines))
                .text_size(px(OSD_TITLE))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(WHITE)),
        )
        .child(when(
            move || copy.with(|header| header.game.is_some()),
            move || {
                text(move || copy.with(|header| header.game.clone()).unwrap_or_default())
                    .test_id("player-card-game")
                    .number_of_lines(1)
                    .text_size(px(OSD_DETAIL))
                    .text_color(rgb(WHITE))
            },
        ))
        .child(when(
            move || copy.with(|header| header.kickoff.is_some()),
            move || {
                text(move || {
                    copy.with(|header| header.kickoff.clone())
                        .unwrap_or_default()
                })
                .test_id("player-card-kickoff")
                .number_of_lines(1)
                .text_size(px(OSD_DETAIL))
                .text_color(secondary())
            },
        ))
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_footer(copy: Memo<PlayerInfoFooter>) -> View {
    view()
        .gap(px(5.0))
        .child(when(
            move || copy.with(|footer| footer.next.is_some()),
            move || {
                text(move || copy.with(|footer| footer.next.clone()).unwrap_or_default())
                    .test_id("player-card-next")
                    .role(AccessibilityRole::Text)
                    .number_of_lines(1)
                    .text_size(px(OSD_DETAIL))
                    .text_color(secondary())
            },
        ))
        .child(when(
            move || copy.with(|footer| footer.rates.is_some()),
            move || {
                text(move || copy.with(|footer| footer.rates.clone()).unwrap_or_default())
                    .test_id("player-rates")
                    .number_of_lines(1)
                    .text_size(px(OSD_DETAIL))
                    .text_color(secondary())
            },
        ))
}

pub(super) fn info_card(
    store: PanelsStore,
    kit: Kit,
    panel: impl Fn() -> Rgba + Copy + 'static,
    body: InfoBody,
) -> impl IntoElement {
    let hooks = store.hooks();
    let game = computed(move || panel_game(store));
    let replay = computed(move || panel_replay(store));
    let kickoff = hooks.replay_kickoff.clone();
    let kickoff = computed(move || kickoff());
    let header = computed(move || header_copy(store, game, replay, kickoff));
    let next = computed({
        let kind = hooks.playing_kind.clone();
        let catalog = hooks.catalog.clone();
        move || {
            if kind().is_on_demand() {
                return None;
            }
            let (channel, now) = program(store);
            let catalog = catalog();
            let p = catalog.program_at(channel, now.end);
            let listing = catalog.listing(channel, p);
            let title = crate::kit::listing_labels::next_title(
                listing,
                p.start >= now.end,
                game.with(Option::is_some) || replay.with(Option::is_some),
                (store.hooks().score_privacy)(),
            )?;
            Some(crate::kit::i18n::trf(
                "Next  {time}  {title}",
                &[
                    ("time", (&clock(p.start)).into()),
                    ("title", (&title).into()),
                ],
            ))
        }
    });
    let footer = computed(move || PlayerInfoFooter {
        next: next.get(),
        rates: rates_line(store),
    });
    let kind = hooks.playing_kind.clone();
    let logo_url = computed(move || {
        if kind().is_on_demand() {
            None
        } else {
            logo(store, program(store).0)
        }
    });
    view()
        .test_id("player-card")
        .flex_row()
        .items_center()
        .gap(px(20.0))
        .px(px(22.0))
        .py(px(16.0))
        .rounded(px(crate::kit::presentation::finish().radius(RADIUS_LARGE)))
        .bg(panel)
        .child(when(
            move || game.with(Option::is_none) || logo_url.with(Option::is_some),
            move || {
                view()
                    .w(px(LOGO_W))
                    .h(px(LOGO_H))
                    .flex_shrink_0()
                    .rounded(px(RADIUS))
                    .bg(tint(WHITE, RESTING_ALPHA))
                    .child(
                        image(crate::kit::content_image::source(move || {
                            logo_url.get().unwrap_or_else(no_logo)
                        }))
                        .w_full()
                        .h_full()
                        .object_fit(ResizeMode::Contain),
                    )
            },
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(5.0))
                .child(body.header(header))
                .child(time_line(store, kit))
                .child(when(
                    move || footer.with(|value| value.next.is_some() || value.rates.is_some()),
                    move || body.footer(footer),
                )),
        )
}

/// "59.94 fps · display 29.97 Hz": what plays beside the display's mode,
/// where the host reports its display (reactive). The display's rate stays
/// across zaps; the stream's comes with each stream's format.
fn rates_line(store: PanelsStore) -> Option<String> {
    let hooks = store.hooks();
    let hz = (hooks.display_hz)();
    let f = (hooks.stream_format)();
    let video = f.width > 0 && f.height > 0;
    rates(crate::kit::i18n::language(), f.fps, video, hz)
}

/// The channel-change banner: number and name, the program on now, its
/// progress and minutes left, in one compact panel. For a game (Sports):
/// its state, the matchup, the channel and how sure Patina is, and on a
/// remote one hint line (Right back to the game before, after a switch).
pub(super) fn banner(
    store: PanelsStore,
    kit: Kit,
    panel: impl Fn() -> Rgba + Copy + 'static,
    body: InfoBody,
) -> impl IntoElement {
    let hooks = store.hooks();
    let game = computed(move || panel_game(store));
    let keys_shown = hooks.keys_shown.clone();
    view().child(
        when(
            move || game.with(Option::is_some),
            move || game_view(store, kit, panel, game, keys_shown.clone(), body),
        )
        .otherwise(move || channel_banner(store, kit, panel, body)),
    )
}

fn channel_banner(
    store: PanelsStore,
    kit: Kit,
    panel: impl Fn() -> Rgba + Copy + 'static,
    body: InfoBody,
) -> View {
    let hooks = store.hooks();
    let keys_shown = hooks.keys_shown.clone();
    let verified_live_listing = hooks.verified_live_listing.clone();
    let live_games_hold = hooks.live_games_hold.clone();
    let replay = computed(move || panel_replay(store));
    let verification = computed(move || {
        replay.with(|replay| replay.as_ref().and_then(|replay| replay.verification_hint))
    });
    let channel = move || program(store).0;
    let name = move || {
        replay.with(|replay| {
            number_and_name(
                store,
                channel(),
                replay.as_ref().map(|replay| replay.channel.as_str()),
            )
        })
    };
    let title = move || {
        let listing = current_listing(store);
        use crate::kit::listing_labels::FixtureReplayStart;
        use crate::kit::sports_words::StartWording;

        replay.with(|replay| {
            let Some(replay) = replay else {
                return crate::kit::listing_labels::listing_with_privacy(
                    listing,
                    false,
                    (store.hooks().score_privacy)(),
                );
            };
            let wording = match replay.fixture_replay {
                Some(FixtureReplayStart::Kickoff) => replay
                    .league
                    .as_ref()
                    .map_or(StartWording::Generic, StartWording::for_league),
                Some(FixtureReplayStart::Programme) => StartWording::Programme,
                None => {
                    return replay.listing(listing);
                }
            };
            wording.watching_replay(&replay.title)
        })
    };
    let native = move || {
        view()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .child(
                text(name)
                    .number_of_lines(1)
                    .text_size(px(OSD_TEXT))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE)),
            )
            .child(
                text(title)
                    .flex_1()
                    .number_of_lines(1)
                    .text_size(px(OSD_TEXT))
                    .text_color(rgb(WHITE)),
            )
    };
    #[cfg(feature = "mixed-screens")]
    let header = body.place(
        body.banner_renderer,
        "banner-channel",
        move || {
            Some(PlayerBannerFrame {
                channel: name(),
                title: title(),
                game_status: None,
                text_size: OSD_TEXT,
                detail_size: OSD_DETAIL,
            })
        },
        native,
    );
    #[cfg(not(feature = "mixed-screens"))]
    let header = {
        let _ = body;
        native()
    };
    view()
        .test_id("player-banner")
        .gap(px(6.0))
        .px(px(20.0))
        .py(px(12.0))
        .rounded(px(crate::kit::presentation::finish().radius(RADIUS_LARGE)))
        .bg(panel)
        .child(header)
        .child(time_line(store, kit))
        .child(when(
            move || {
                shows_game_hint(&*keys_shown)
                    && (verification.get().is_some()
                        || live_games_hold() && verified_live_listing())
            },
            move || {
                game_hint_line(move || {
                    verification
                        .get()
                        .map_or_else(|| live_games_hint(true), verification_hint)
                        .to_owned()
                })
            },
        ))
}

/// The game's state now: Live, Final, or still to come. Scores never show.
fn state_word(game: &PanelGame) -> &'static str {
    match game.fixture.state {
        GameState::Live => crate::kit::i18n::tr("Live"),
        GameState::Final => crate::kit::sports_words::finished_label(game.league.as_ref()),
        GameState::Unreported => "",
        GameState::Upcoming => crate::kit::i18n::tr("Upcoming"),
        GameState::Postponed => crate::kit::i18n::tr("Postponed"),
        GameState::Canceled => crate::kit::i18n::tr("Canceled"),
    }
}

/// The stage of play and the strength of the local evidence.
fn game_status(game: &PanelGame) -> String {
    let state = state_word(game);
    let sure = match game.fixture.sure {
        Sure::Verified => crate::kit::i18n::tr("On your channels"),
        Sure::Confirmed => crate::kit::sports_words::channel_confirmed(),
        Sure::Unsure => return state.to_owned(),
    };
    joined(state, sure)
}

/// The two, without a separator for a state that has no word.
fn joined(state: &str, rest: &str) -> String {
    if state.is_empty() {
        rest.to_owned()
    } else {
        format!("{state} · {rest}")
    }
}

fn banner_status(game: &PanelGame) -> String {
    if game.fixture.sure == Sure::Unsure {
        joined(state_word(game), crate::kit::i18n::tr("Not verified"))
    } else {
        game_status(game)
    }
}

fn live_games_hint(live_games_hold: bool) -> &'static str {
    if live_games_hold {
        crate::kit::i18n::tr("Hold OK for Live games")
    } else {
        crate::kit::i18n::tr("OK: play bar, with Live games")
    }
}

fn verification_hint(noun: GameNoun) -> &'static str {
    crate::kit::i18n::tr(match noun {
        GameNoun::Game => "OK: Is this the game?",
        GameNoun::Match => "OK: Is this the match?",
    })
}

/// The remote's shortcut to Live games and, after a switch, the previous game.
fn hint(game: &PanelGame, live_games_hold: bool) -> String {
    if game.fixture.can_verify {
        let noun = crate::kit::sports_words::fixture_noun(game.league.as_ref());
        return verification_hint(noun).to_owned();
    }
    let ok = live_games_hint(live_games_hold);
    match &game.fixture.back_to {
        Some(back) => format!(
            "{ok} · {}",
            crate::kit::i18n::trf("Right: back to {game}", &[("game", back.into())])
        ),
        None => ok.to_owned(),
    }
}

fn shows_game_hint(keys_shown: &dyn Fn() -> bool) -> bool {
    crate::kit::scale::tv() || keys_shown()
}

fn game_hint_line(words: impl Fn() -> String + 'static) -> impl IntoElement {
    text(words)
        .test_id("player-banner-hint")
        .number_of_lines(1)
        // Hints read from across the room: 16 points at least.
        .text_size(px(OSD_TEXT))
        .text_color(secondary())
}

fn game_view(
    store: PanelsStore,
    kit: Kit,
    panel: impl Fn() -> Rgba + Copy + 'static,
    game: Memo<Option<PanelGame>>,
    keys_shown: std::rc::Rc<dyn Fn() -> bool>,
    body: InfoBody,
) -> View {
    let read = move |f: fn(&PanelGame) -> String| {
        move || game.with(|g| g.as_ref().map(f).unwrap_or_default())
    };
    let native = move || {
        view()
            .gap(px(4.0))
            .child(
                text(read(|game| game.fixture.title.clone()))
                    .test_id("player-banner-game")
                    .number_of_lines(2)
                    .text_size(px(OSD_TEXT))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(WHITE)),
            )
            .child(
                text(read(|game| game.fixture.channel.clone()))
                    .test_id("player-banner-channel")
                    .number_of_lines(2)
                    .text_size(px(OSD_DETAIL))
                    .text_color(secondary()),
            )
            .child(
                text(read(banner_status))
                    .test_id("player-banner-where")
                    .number_of_lines(2)
                    .text_size(px(OSD_DETAIL))
                    .text_color(rgb(WHITE)),
            )
    };
    #[cfg(feature = "mixed-screens")]
    let header = body.place(
        body.banner_renderer,
        "banner-game",
        move || {
            game.with(|game| {
                game.as_ref().map(|game| PlayerBannerFrame {
                    channel: game.fixture.channel.clone(),
                    title: game.fixture.title.clone(),
                    game_status: Some(banner_status(game)),
                    text_size: OSD_TEXT,
                    detail_size: OSD_DETAIL,
                })
            })
        },
        native,
    );
    #[cfg(not(feature = "mixed-screens"))]
    let header = {
        let _ = body;
        native()
    };
    view()
        .test_id("player-banner")
        .accessible(true)
        .label(read(|game| {
            format!(
                "{} · {} · {}",
                game.fixture.title,
                game.fixture.channel,
                banner_status(game)
            )
        }))
        .gap(px(4.0))
        .px(px(20.0))
        .py(px(12.0))
        .rounded(px(crate::kit::presentation::finish().radius(RADIUS_LARGE)))
        .bg(panel)
        .child(header)
        .child(time_line(store, kit))
        .child(when(
            move || shows_game_hint(&*keys_shown),
            move || {
                let live_games_hold = store.hooks().live_games_hold;
                game_hint_line(move || {
                    game.with(|g| {
                        g.as_ref()
                            .map(|g| hint(g, live_games_hold()))
                            .unwrap_or_default()
                    })
                })
            },
        ))
}

/// Stream badge `index` (resolution class, frame rate, audio layout), once
/// the player reported it.
#[cfg(any(test, not(patina_embedded_ui)))]
fn badge(copy: Memo<PlayerInfoHeader>, index: usize) -> impl IntoElement {
    let present = move || copy.with(|header| !header.badges[index].is_empty());
    let shown = move || copy.with(|header| header.show_badges);
    text(move || copy.with(|header| header.badges[index].clone()))
        .test_id(&format!("player-info-badge-{index}"))
        .px(move || px(if present() { 6.0 } else { 0.0 }))
        .py(px(1.0))
        .rounded(px(4.0))
        .text_size(px(OSD_BADGE))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(WHITE))
        .bg(move || tint(WHITE, if present() { RESTING_ALPHA * 3 } else { 0 }))
        .accessibility_elements_hidden(move || !shown() || !present())
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use iptv_epg::GuideStore;
    use iptv_guide::EpgSchedule;
    use iptv_guide::combined::{CombinedSchedule, SourceSchedule};

    use crate::kit::content_image::channel_logo as logo_in;

    const NOW: i64 = 1_800_000_000;

    /// A generated playlist: one channel with an http(s) logo, one with a
    /// logo the image loader must not be handed, one without.
    fn playlist(name: &str) -> EpgSchedule {
        let parsed = iptv_providers::m3u::parse_m3u(&format!(
            "#EXTM3U\n\
             #EXTINF:-1 tvg-logo=\" https://logo.example.test/{name}.png \",{name} One\n\
             http://stream.example.test/{name}/1\n\
             #EXTINF:-1 tvg-logo=\"file:///generated/{name}.png\",{name} Two\n\
             http://stream.example.test/{name}/2\n\
             #EXTINF:-1,{name} Three\n\
             http://stream.example.test/{name}/3\n"
        ));
        EpgSchedule::from_catalog(
            &parsed.groups,
            &parsed.channels.items,
            GuideStore::default(),
            NOW,
        )
    }

    #[test]
    fn a_single_playlist_card_shows_only_http_logos() {
        let schedule = playlist("alpha");
        assert_eq!(
            logo_in(&schedule, 0).as_deref(),
            Some("https://logo.example.test/alpha.png")
        );
        assert_eq!(logo_in(&schedule, 1), None);
        assert_eq!(logo_in(&schedule, 2), None);
        assert_eq!(logo_in(&schedule, 99), None);
    }

    #[test]
    fn a_combined_playlist_card_shows_the_owning_playlists_logo() {
        let part = |id, name: &str| SourceSchedule {
            id,
            name: name.into(),
            schedule: Rc::new(playlist(name)),
        };
        let all = CombinedSchedule::new(vec![part(1, "alpha"), part(2, "beta")], NOW);
        // Channels 0..3 are the first playlist's, 3..6 the second's.
        assert_eq!(
            logo_in(&all, 0).as_deref(),
            Some("https://logo.example.test/alpha.png")
        );
        assert_eq!(
            logo_in(&all, 3).as_deref(),
            Some("https://logo.example.test/beta.png")
        );
        assert_eq!(logo_in(&all, 4), None);
        assert_eq!(logo_in(&all, 5), None);
        assert_eq!(logo_in(&all, 99), None);
    }

    #[test]
    fn playback_status_and_verification_shortcut_use_the_fixture_league() {
        use iptv_core::sports::{EventKey, LeagueKey};
        use iptv_presentation::sports::watching::GameOnScreen;

        use super::{GameState, PanelGame, Sure, banner_status, hint, state_word};
        use crate::kit::i18n::in_language;

        let mut game = PanelGame {
            fixture: GameOnScreen {
                event: EventKey("generated-fixture".into()),
                state: GameState::Final,
                matchup: None,
                title: "Generated Bayview – Red Valley".into(),
                channel: "Local B".into(),
                sure: Sure::Unsure,
                back_to: None,
                can_verify: true,
            },
            league: None,
        };
        for (locale, league, status, shortcut) in [
            (
                "en",
                "premier-league",
                "Full time",
                "OK: Is this the match?",
            ),
            ("en", "nfl", "Final", "OK: Is this the game?"),
            (
                "fr",
                "premier-league",
                "Fin du match",
                "OK : Est-ce le match ?",
            ),
            ("fr", "nfl", "Terminé", "OK : Est-ce le match ?"),
        ] {
            game.league = Some(LeagueKey(league.into()));
            in_language(locale, || {
                assert_eq!(state_word(&game), status, "{locale}/{league}");
                assert_eq!(hint(&game, false), shortcut, "{locale}/{league}");
                assert_eq!(
                    format!(
                        "{} · {} · {}",
                        game.fixture.title,
                        game.fixture.channel,
                        banner_status(&game)
                    ),
                    format!(
                        "Generated Bayview – Red Valley · Local B · {status} · {}",
                        crate::kit::i18n::tr("Not verified")
                    )
                );
            });
        }
    }

    #[test]
    fn media_labels_follow_recording_vod_and_live_without_cached_copy() {
        use crate::stores::fakes::panels::{FakePanelsPort, FakePanelsState, hooks};
        use crate::stores::panels::{PanelsHooks, PanelsStore};
        use nsh_core::element::{Runtime, create_root};
        use nsh_core::prelude::*;

        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let recording = signal(None::<(String, String)>);
            let vod = signal(false);
            let title = signal(None::<String>);
            let store = PanelsStore::new(
                FakePanelsPort {
                    state: Rc::new(FakePanelsState::default()),
                },
                PanelsHooks {
                    recorded_info: Rc::new(move || recording.get()),
                    playing_kind: Rc::new(move || {
                        if vod.get() {
                            crate::PlayingKind::Vod
                        } else {
                            crate::PlayingKind::Nothing
                        }
                    }),
                    vod_title: Rc::new(move || title.get()),
                    ..hooks()
                },
            );
            let labels = computed(move || super::media_labels(store));
            assert_eq!(labels.get(), None);
            recording.set(Some(("Episode".into(), "Station".into())));
            assert_eq!(
                labels.get(),
                Some(("Episode".into(), Some("Station".into())))
            );
            recording.set(None);
            vod.set(true);
            assert_eq!(labels.get(), Some((String::new(), None)));
            title.set(Some("Film".into()));
            assert_eq!(labels.get(), Some(("Film".into(), None)));
            vod.set(false);
            assert_eq!(labels.get(), None);
        });
        owner.dispose();
    }

    #[test]
    fn line_kind_tracks_live_catch_up_on_demand_and_no_channel() {
        use std::cell::RefCell;

        use nsh_core::element::{Runtime, create_root};
        use nsh_core::prelude::*;

        use super::{Line, line_kind};
        use crate::Playback;
        use crate::stores::fakes::panels::{FakePanelsPort, FakePanelsState, hooks};
        use crate::stores::panels::{PanelsHooks, PanelsStore};

        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let playback_kind = signal(Playback::Live);
            let on_demand = signal(false);
            let playing_channel = signal(Some(1usize));

            let store = PanelsStore::new(
                FakePanelsPort {
                    state: Rc::new(FakePanelsState::default()),
                },
                PanelsHooks {
                    playback_kind: Rc::new(move || playback_kind.get()),
                    replay_controls: Rc::new(move || {
                        matches!(playback_kind.get(), Playback::CatchUp { .. }) || on_demand.get()
                    }),
                    playing_kind: Rc::new(move || {
                        crate::SurfacePlay::new(
                            playing_channel.get(),
                            playback_kind.get(),
                            on_demand.get(),
                            false,
                        )
                        .content()
                    }),
                    playing_channel: Rc::new(move || playing_channel.get()),
                    ..hooks()
                },
            );

            let observed = Rc::new(RefCell::new(Vec::new()));
            let observed_in_computed = Rc::clone(&observed);
            let kind = computed(move || {
                let k = line_kind(store);
                observed_in_computed.borrow_mut().push(k);
                k
            });

            // Live with channel -> Progress.
            assert_eq!(kind.get(), Line::Progress);

            // No channel (still Live, not on-demand) -> Progress.
            playing_channel.set(None);
            assert_eq!(kind.get(), Line::Progress);

            // Catch-up -> Seek (tracked update).
            playing_channel.set(Some(1));
            playback_kind.set(Playback::CatchUp {
                start: 60,
                offset: 5,
                window: None,
            });
            assert_eq!(kind.get(), Line::Seek);

            // Back to Live -> Progress (tracked update).
            playback_kind.set(Playback::Live);
            assert_eq!(kind.get(), Line::Progress);

            // On-demand (recording or VOD) -> Seek (tracked update).
            on_demand.set(true);
            assert_eq!(kind.get(), Line::Seek);

            // Back to Live -> Progress (tracked update).
            on_demand.set(false);
            assert_eq!(kind.get(), Line::Progress);
            assert_eq!(
                *observed.borrow(),
                vec![
                    Line::Progress,
                    Line::Seek,
                    Line::Progress,
                    Line::Seek,
                    Line::Progress,
                ],
                "line_kind must reactively track playback_kind and on_demand_active"
            );
        });
        owner.dispose();
    }
}
