//! Compact single-line program metadata above the transport controls. A
//! game (Sports) shows its matchup as the title.

use iptv_presentation::tracks::fps_label;
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;

use crate::kit::fonts::{
    OSD_BADGE, OSD_COMPACT_DETAIL, OSD_COMPACT_TITLE, OSD_COMPACT_TV_TITLE, OSD_DETAIL, SANS,
    fit_text_size, unscaled_text_width,
};
use crate::kit::i18n::tr;
use crate::kit::playback_schedule::PlaybackSchedule;
use crate::kit::scale::font_px;
use crate::stores::play_bar::PlayBarStore;
use crate::theme::{RADIUS, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::tint;
use crate::wiring::schedule_clock::clock;
use iptv_presentation::sports::watching::{GameOnScreen, Sure};

use super::{WHITE, progress};

/// Estimated single-line header height including vertical padding.
pub(super) const ESTIMATED_HEIGHT: f32 = 30.0;
const LIVE_BG: u32 = 0xA93D42;
/// Minimum viewport width to show the "Next" preview.
const NEXT_MIN_WIDTH: f32 = 720.0;
/// Minimum viewport width to show secondary stream quality badges (resolution, fps).
const QUALITY_MIN_WIDTH: f32 = 480.0;

#[derive(Clone, PartialEq, Eq)]
struct ProgramInfo {
    channel: String,
    channel_number: Option<u32>,
    title: String,
    next: Option<(String, String)>,
}

fn program_info(
    store: PlayBarStore,
    game: Option<&GameOnScreen>,
    compact: bool,
) -> Option<ProgramInfo> {
    let hooks = store.hooks();
    let kind = (hooks.playing_kind)();
    if kind.is_on_demand() || (hooks.playing_channel)().is_none() {
        return None;
    }
    let (channel, program) = progress::program(store);
    let catalog = (hooks.catalog)();
    let replay = (hooks.replay_labels)();
    let privacy = (hooks.score_privacy)();
    let channel_label = game
        .map(|game| game.channel.as_str())
        .or_else(|| replay.as_ref().map(|replay| replay.channel.as_str()));
    let next = if kind.live_channel().is_some() {
        let next = catalog.program_at(channel, program.end);
        crate::kit::listing_labels::next_title(
            catalog.listing(channel, next),
            next.start >= program.end,
            true,
            privacy,
        )
        .map(|title| (clock(next.start), title))
    } else {
        None
    };
    let number = (hooks.channel_number)(channel);
    let name = (hooks.channel_name)(channel);
    let (channel_number, display_channel) = if compact && number.is_some() {
        (
            number,
            crate::kit::listing_labels::compact_channel_name(name, privacy),
        )
    } else if channel_label.is_some() {
        (
            None,
            crate::kit::listing_labels::playback_channel(number, &name, channel_label, privacy),
        )
    } else {
        (
            None,
            crate::kit::listing_labels::channel_label(&name, number, privacy),
        )
    };
    Some(ProgramInfo {
        channel_number,
        channel: display_channel,
        title: game.map_or_else(
            || {
                let listing = (hooks.playback_kind)().listing(&*catalog, channel, program);
                match &replay {
                    Some(replay) => replay.listing(listing),
                    None => {
                        crate::kit::listing_labels::listing_with_privacy(listing, false, privacy)
                    }
                }
            },
            |game| game.title.clone(),
        ),
        next,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct StatusBadge {
    label: &'static str,
    live: bool,
}

/// Window-local program metadata used by both renderers. Schedule reads and
/// privacy filtering stay here, separate from the timeline's elapsed state.
#[derive(Clone, Copy)]
pub(crate) struct Header {
    game: Memo<Option<GameOnScreen>>,
    compact: Memo<bool>,
    program: Memo<Option<ProgramInfo>>,
    title: Memo<String>,
    next: Memo<Option<String>>,
    status: Memo<Option<StatusBadge>>,
    paused_verification: Memo<Option<&'static str>>,
    resolution: Memo<Option<String>>,
    fps: Memo<Option<String>>,
    title_size: f32,
    detail_size: f32,
}

impl Header {
    pub(crate) fn new(store: PlayBarStore) -> Self {
        let hooks = store.hooks();
        let game_hook = hooks.game;
        let game = computed(move || game_hook());
        let playing_kind = hooks.playing_kind;
        let kind = computed(move || playing_kind());
        let is_paused = hooks.is_paused;
        let paused = computed(move || is_paused());
        let compact =
            computed(move || crate::kit::layout::sports_agenda() && game.with(Option::is_some));
        let program = computed(move || {
            let compact = compact.get();
            game.with(|game| program_info(store, game.as_ref(), compact))
        });
        let title = computed(move || {
            let title = (hooks.on_demand_title)()
                .or_else(|| program.with(|p| p.as_ref().map(|p| p.title.clone())));
            title
                .filter(|title| !title.trim().is_empty())
                .or_else(|| {
                    if kind.get().is_on_demand() || program.with(Option::is_some) {
                        return None;
                    }
                    (hooks.playing_channel)().map(|ch| {
                        crate::kit::listing_labels::channel_label(
                            &(hooks.channel_name)(ch),
                            None,
                            (hooks.score_privacy)(),
                        )
                    })
                })
                .unwrap_or_default()
        });
        let next = computed(move || {
            if crate::kit::viewport::size().width.0 < NEXT_MIN_WIDTH {
                return None;
            }
            program.with(|p| {
                let (time, title) = p.as_ref()?.next.as_ref()?;
                Some(format!("{} {time} · {title}", tr("Next")))
            })
        });
        let unsure = move || game.with(|g| g.as_ref().is_some_and(|g| g.sure == Sure::Unsure));
        let status = computed(move || {
            if program.with(Option::is_none) {
                return None;
            }
            let live = !paused.get() && kind.get().live_channel().is_some();
            let label = if paused.get() {
                tr("PAUSED")
            } else if live && unsure() {
                tr("NOT VERIFIED")
            } else if live {
                tr("LIVE")
            } else {
                tr("CATCH-UP")
            };
            Some(StatusBadge {
                label,
                live: live && !unsure(),
            })
        });
        let paused_verification = computed(move || {
            (paused.get() && unsure() && program.with(Option::is_some)).then(|| tr("NOT VERIFIED"))
        });
        let show_quality = computed(move || {
            let width = crate::kit::viewport::size().width.0;
            let minimum = if compact.get() {
                crate::kit::scale::text_room(QUALITY_MIN_WIDTH)
            } else {
                QUALITY_MIN_WIDTH
            };
            width >= minimum && !crate::kit::scale::phone()
        });
        let resolution = computed(move || {
            show_quality
                .get()
                .then(|| (hooks.video_size)().map(|(_, height)| format!("{height}p")))
                .flatten()
        });
        let fps = computed(move || {
            show_quality
                .get()
                .then(|| fps_label((hooks.stream_fps)()))
                .flatten()
        });
        let (title_size, detail_size) = if idiom() == Idiom::Tv {
            (OSD_COMPACT_TV_TITLE, OSD_DETAIL)
        } else {
            (OSD_COMPACT_TITLE, OSD_COMPACT_DETAIL)
        };
        Self {
            game,
            compact,
            program,
            title,
            next,
            status,
            paused_verification,
            resolution,
            fps,
            title_size,
            detail_size,
        }
    }

    #[cfg(feature = "mixed-screens")]
    pub(super) fn needs_native(self) -> bool {
        // Ordinary titles use the renderer even in portrait. Only compact games
        // need a separate channel number, measured team names and a second
        // line for Next. The single-row header frame cannot express those.
        self.compact.get()
    }

    #[cfg(feature = "mixed-screens")]
    pub(crate) fn frame(self) -> PlayBarHeaderFrame {
        let status = self.status.get();
        PlayBarHeaderFrame {
            channel: self
                .program
                .with(|p| p.as_ref().map_or_else(String::new, |p| p.channel.clone())),
            separator: self.program.with(Option::is_some) && self.title.with(|t| !t.is_empty()),
            title: self.title.get(),
            next: self.next.get(),
            status: status.map(|s| s.label.into()),
            status_background: if status.is_some_and(|s| s.live) {
                format!("#{LIVE_BG:06X}")
            } else {
                quality_css()
            },
            paused_verification: self.paused_verification.get().map(String::from),
            resolution: self.resolution.get(),
            fps: self.fps.get(),
            title_size: self.title_size,
            detail_size: self.detail_size,
            badge_size: OSD_BADGE,
            secondary_color: format!("#{WHITE:06X}{TEXT_SECONDARY_ALPHA:02X}"),
            badge_background: quality_css(),
        }
    }
}

#[cfg(feature = "mixed-screens")]
pub(super) fn mixed(
    header: Header,
    renderer: Prop<Option<Renderer<PlayBarHeaderFrame>>>,
    surface: usize,
) -> impl IntoElement {
    when(
        move || renderer.get().is_some() && !header.needs_native(),
        move || {
            let frame = computed(move || header.frame());
            let key = format!("play-bar-header:{surface}");
            dynamic(move || {
                renderer.get().map(|render| {
                    render
                        .render(key.clone(), frame.get())
                        .pointer_events(PointerEvents::None)
                })
            })
        },
    )
    .otherwise(move || native(header))
}

pub(super) fn native(header: Header) -> impl IntoElement {
    let Header {
        game,
        compact,
        program,
        title,
        next,
        status,
        paused_verification,
        resolution,
        fps,
        title_size,
        detail_size,
    } = header;
    // Only the stream quality chip takes the surface finish. Keep status
    // and verification badges consistent with the native warning cues.
    let quality_radius = crate::kit::presentation::finish().radius(RADIUS);
    let compact_matchup =
        move || compact.get() && game.with(|g| g.as_ref().is_some_and(|g| g.matchup.is_some()));
    let title_width = signal(0.0_f32);
    let number =
        computed(move || program.with(|p| p.as_ref()?.channel_number.map(|n| n.to_string())));
    let has_channel_name =
        move || program.with(|p| p.as_ref().is_some_and(|p| !p.channel.is_empty()));
    let secondary = tint(WHITE, TEXT_SECONDARY_ALPHA);
    let fitted_title = computed(move || {
        if compact_matchup() {
            let width = title_width.get();
            let measure = unscaled_text_width(title_size, SANS, 700);
            return game.with(|game| {
                game.as_ref()
                    .and_then(|game| game.matchup.as_ref())
                    .map_or_else(
                        || title.get(),
                        |matchup| matchup.compact_title(|text| measure(text) <= width),
                    )
            });
        }
        title.get()
    });
    let next_label = move || {
        text(move || next.get().unwrap_or_default())
            .test_id("bar-next")
            .role(AccessibilityRole::Text)
            .number_of_lines(1)
            .text_right()
            .text_size(px(detail_size))
            .text_color(secondary)
    };
    let row = view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(4.0))
        .py(px(1.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(when(
                    move || number.with(Option::is_some),
                    move || {
                        text(move || number.get().unwrap_or_default())
                            .test_id("bar-channel-number")
                            .flex_shrink_0()
                            .text_size(px(detail_size))
                            .text_color(secondary)
                    },
                ))
                .child(when(has_channel_name, move || {
                    text(move || {
                        program.with(|p| p.as_ref().map_or_else(String::new, |p| p.channel.clone()))
                    })
                    .test_id("bar-channel-name")
                    .flex_shrink(2.0)
                    .min_w(px(0.0))
                    .max_w(percentage(0.35))
                    .number_of_lines(1)
                    .text_size(px(detail_size))
                    .text_color(secondary)
                }))
                .child(when(
                    move || program.with(Option::is_some) && title.with(|t| !t.is_empty()),
                    move || {
                        text("·")
                            .flex_shrink_0()
                            .text_size(px(detail_size))
                            .text_color(secondary)
                    },
                ))
                .child(
                    text(move || fitted_title.get())
                        .test_id("bar-title")
                        .label(move || title.get())
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .style_when(compact_matchup, |style| style.flex_1())
                        .on_layout(move |bounds: &Bounds<Points>| {
                            title_width.set(bounds.size.width.0)
                        })
                        .number_of_lines(1)
                        .font_family(SANS)
                        .text_overflow(move || {
                            if compact_matchup() {
                                nsh_core::EllipsizeMode::Clip
                            } else {
                                nsh_core::EllipsizeMode::default()
                            }
                        })
                        .text_size(move || {
                            if compact_matchup() {
                                fitted_title.with(|text| {
                                    fit_text_size(
                                        font_px(title_size),
                                        text,
                                        title_width.get(),
                                        unscaled_text_width(title_size, SANS, 700),
                                    )
                                })
                            } else {
                                px(title_size)
                            }
                        })
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(WHITE)),
                )
                .child(when(
                    move || status.with(Option::is_some),
                    move || {
                        badge(
                            RADIUS,
                            move || status.get().map_or_else(String::new, |s| s.label.into()),
                            move || {
                                if status.get().is_some_and(|s| s.live) {
                                    rgb(LIVE_BG)
                                } else {
                                    quality_bg()
                                }
                            },
                        )
                    },
                ))
                .child(when(
                    move || paused_verification.with(Option::is_some),
                    move || {
                        badge(
                            RADIUS,
                            move || paused_verification.get().unwrap_or_default().into(),
                            quality_bg,
                        )
                    },
                ))
                .child(when(
                    move || resolution.with(Option::is_some),
                    move || {
                        badge(
                            quality_radius,
                            move || resolution.get().unwrap_or_default(),
                            quality_bg,
                        )
                    },
                ))
                .child(when(
                    move || fps.with(Option::is_some),
                    move || {
                        text(move || fps.get().unwrap_or_default())
                            .flex_shrink_0()
                            .text_size(px(OSD_BADGE))
                            .text_color(secondary)
                    },
                )),
        )
        .child(when(
            move || !compact.get() && next.with(Option::is_some),
            move || {
                next_label()
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .max_w(percentage(0.28))
            },
        ));
    view().flex_col().child(row).child(when(
        move || compact.get() && next.with(Option::is_some),
        move || next_label().px(px(4.0)),
    ))
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct PlayBarHeaderFrame {
    pub channel: String,
    pub separator: bool,
    pub title: String,
    pub next: Option<String>,
    pub status: Option<String>,
    pub status_background: String,
    pub paused_verification: Option<String>,
    pub resolution: Option<String>,
    pub fps: Option<String>,
    pub title_size: f32,
    pub detail_size: f32,
    pub badge_size: f32,
    pub secondary_color: String,
    pub badge_background: String,
}

#[cfg(feature = "mixed-screens")]
fn quality_css() -> String {
    format!("#{WHITE:06X}{:02X}", RESTING_ALPHA * 3)
}

fn quality_bg() -> Rgba {
    tint(WHITE, RESTING_ALPHA * 3)
}

fn badge(
    radius: f32,
    label: impl Fn() -> String + 'static,
    bg: impl Fn() -> Rgba + 'static,
) -> impl IntoElement {
    text(label)
        .flex_shrink_0()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(radius))
        .text_size(px(OSD_BADGE))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(WHITE))
        .bg(bg)
}
