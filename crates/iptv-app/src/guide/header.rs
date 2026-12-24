//! The guide's header: the preview at the top left (the video layer is laid
//! out under it in guide mode, `panels::preview_rect`) and, to its right,
//! the focused channel and its source, then the program's title, timing
//! and description.

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use crate::kit::i18n::{tr, trf};

use iptv_core::guide::Schedule;
use std::time::Duration;

use nsh_core::prelude::*;

use crate::guide::panels::{PREVIEW_MARGIN, PREVIEW_RADIUS};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{HEADER_BODY, HEADER_TIMES, HEADER_TITLE, MEDIUM, SANS};
use crate::kit::layout::{COLUMN_GAP, DETAILS_GAP, MAX_TIMES_LINES, TIMES_GAP, TIMES_PROGRESS_W};
use crate::kit::scale::Scale;
use crate::stores::guide::GuideStore;
use crate::theme::{BRIGHT_TEXT, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::{ViewMode, clock, tint};
use iptv_core::guide::{Airing, Program};
use iptv_presentation::guide::Pane;

const WHITE: u32 = 0xFFFFFF;
/// The progress bar on the times line (at full size: it, the type and the
/// gaps scale with the grid, `scale.rs`).
const PROGRESS_H: f32 = 4.0;
/// Lines of description under the times.
const BODY_LINES: u32 = 4;
/// The opaque ring that rounds the video's corners in the preview.
const RING: f32 = 12.0;

fn secondary() -> Rgba {
    tint(WHITE, TEXT_SECONDARY_ALPHA)
}

/// Keep the date of the schedule in view. Today's clock belongs beside
/// today's date only. The timeline already labels the browsed hours.
pub(super) fn ruler_label(catalog: &dyn Schedule, shown: i32, now: i32) -> String {
    use crate::kit::clock::offset_minutes;
    use iptv_presentation::clock::day_at;
    let at = iptv_core::guide::unix_of(catalog, shown);
    let current = iptv_core::guide::unix_of(catalog, now);
    let offset = offset_minutes(at);
    let day = crate::kit::clock::date_only(at);
    if day_at(at, offset) == day_at(current, offset_minutes(current)) {
        format!("{day}  {}", crate::kit::clock::time_only(current))
    } else {
        day
    }
}

/// The focused program: data version (a schedule swap re-renders even on
/// equal minutes), now, row, catalog channel, program. `None` on an
/// empty list.
type Focused = Option<(u64, i32, usize, usize, Program)>;

/// Its times, in our words.
fn span(p: Program) -> String {
    format!("{} – {}", clock(p.start), clock(p.end))
}

/// How far along it is, in our words.
fn left(now: i32, p: Program) -> String {
    let timing = iptv_presentation::player_info::ProgramTiming::in_guide(p, now);
    match timing.airing {
        Airing::Live => trf(
            "{minutes} min left",
            &[("minutes", timing.minutes_remaining.into())],
        ),
        Airing::Upcoming => trf(
            "in {minutes} min",
            &[("minutes", timing.minutes_remaining.into())],
        ),
        Airing::Ended => tr("ended").to_owned(),
    }
}

fn preview(store: GuideStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    // Transparent while something plays: the video layer sits under this
    // rectangle in guide mode. A tap opens full screen.
    let idle = move || !(store.hooks().has_active_playback)();
    let suggest_channel = move || idle() && store.list_len() > 0;
    let focused = move || kit.keys_shown() && store.focus_pane() == Pane::Preview;
    view()
        .test_id("guide-preview")
        .role(AccessibilityRole::Button)
        .label(move || {
            if suggest_channel() {
                tr("Choose an available channel")
            } else if idle() {
                tr("Nothing playing")
            } else {
                tr("Back to the player")
            }
        })
        .accessibility_state(move || AccessibilityState {
            selected: focused(),
            ..Default::default()
        })
        .border(px(3.0))
        .border_color(move || {
            tint(
                kit.with_theme(|t| t.accent.light),
                if focused() { 255 } else { 0 },
            )
        })
        .w(move || px((store.hooks().guide_header)().preview.0))
        .h(move || px((store.hooks().guide_header)().preview.1))
        .rounded(px(PREVIEW_RADIUS))
        .bg(move || {
            let cell = kit.with_theme(|t| t.guide().cell);
            if idle() {
                crate::guide::panels::grid_fill(store, cell)
            } else {
                tint(cell, 0)
            }
        })
        .items_center()
        .justify_center()
        // Keep the empty-state copy below the overlaid Groups/Menu control.
        // On short previews the chevron has no caption, so use its side.
        .pt(move || {
            let touch = crate::kit::ui_kit::TOUCH;
            px(
                if idle()
                    && corner_back_shown(store, kit)
                    && (store.hooks().guide_header)().preview.1 >= 2.0 * touch
                {
                    touch
                } else {
                    0.0
                },
            )
        })
        .pl(move || {
            let touch = crate::kit::ui_kit::TOUCH;
            px(
                if idle()
                    && corner_back_shown(store, kit)
                    && (store.hooks().guide_header)().preview.1 < 2.0 * touch
                {
                    touch + 8.0
                } else {
                    0.0
                },
            )
        })
        .disabled(idle)
        .on_press(move || {
            touch.notify();
            let hooks = store.hooks();
            if !idle() && !(hooks.guide_order_open)() && !(hooks.inline_order_open)() {
                (hooks.enter_fullscreen)();
                (hooks.show_playing_panel)();
            }
        })
        .child(
            text(move || if idle() { tr("Nothing playing") } else { "" })
                .font_family(SANS)
                .text_size(move || size.text_px(HEADER_TIMES))
                .number_of_lines(1)
                .max_w(percentage(1.0))
                .text_center()
                .text_color(secondary()),
        )
        .child(when(suggest_channel, move || {
            text(move || tr("Choose an available channel"))
                .font_family(SANS)
                .font_weight(MEDIUM)
                .text_size(move || size.text_px(HEADER_TIMES))
                .max_w(percentage(1.0))
                .number_of_lines(2)
                .text_center()
                .text_color(rgb(BRIGHT_TEXT))
        }))
}

/// Rounds the video's corners: a ring of the window color whose inner edge
/// is the preview's rounded rectangle (guide mode only).
fn preview_ring(store: GuideStore, kit: Kit) -> impl IntoElement {
    view()
        .absolute()
        .left(px(PREVIEW_MARGIN - RING))
        .top(px(PREVIEW_MARGIN - RING))
        .w(move || px((store.hooks().guide_header)().preview.0 + 2.0 * RING))
        .h(move || px((store.hooks().guide_header)().preview.1 + 2.0 * RING))
        .border(px(RING))
        .rounded(px(PREVIEW_RADIUS + RING))
        .border_color(move || rgb(kit.with_theme(|t| t.background.window)))
        .opacity(move || {
            let shown =
                (store.hooks().mode)() == ViewMode::Guide && (store.hooks().has_active_playback)();
            if shown { 1.0_f32 } else { 0.0 }
        })
        .pointer_events(PointerEvents::None)
}

/// Keys closer together than this are a held key: the description waits
/// for them to pause.
const SETTLE: Duration = Duration::from_millis(160);

/// The focused program as the description shows it: at once after a
/// pause, blank while keys repeat (a held key moves the focus 15–20 times a
/// second, and laying out four lines of description each time costs a TV
/// box more than the rest of the move), then the program the keys
/// stopped on.
fn settled(store: GuideStore, program: Memo<Focused>) -> Signal<Focused> {
    let shown = signal(program.get_untracked());
    let last = stored(None::<u64>);
    let generation = stored(0_u32);
    effect(move || {
        let p = program.get();
        let now = (store.hooks().now_ms)();
        let held = last
            .with(|l| l.replace(now))
            .is_some_and(|t| now.saturating_sub(t) < SETTLE.as_millis() as u64);
        let g = generation.with(|g| {
            *g += 1;
            *g
        });
        if !held {
            shown.set(p);
            return;
        }
        if shown.with_untracked(Option::is_some) {
            shown.set(None);
        }
        let _task = set_timeout(SETTLE, move || {
            if generation.with(|now| *now == g) {
                shown.set(program.get_untracked());
            }
        });
    });
    shown
}

/// Clean channel name and `{playlist} · {group}` source line for catalog index `channel`.
fn channel_labels(
    catalog: &dyn Schedule,
    channel: usize,
    single_playlist: Option<&str>,
) -> (String, String) {
    if channel >= catalog.channel_count() {
        return (String::new(), String::new());
    }
    let playlist = catalog.channel_playlist(channel).or(single_playlist);
    let group = catalog
        .channel_group_label(channel)
        .map(crate::kit::listing_labels::group);
    let source = match (playlist.filter(|name| !name.is_empty()), group) {
        (Some(playlist), Some(group)) if !group.is_empty() => format!("{playlist} · {group}"),
        (Some(playlist), _) => playlist.to_owned(),
        (None, group) => group.unwrap_or_default(),
    };
    (catalog.channel_name(channel), source)
}

fn details(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    program: Memo<Focused>,
    settled: Signal<Focused>,
    size: Scale,
) -> impl IntoElement {
    // Read once per focused program (a stored guide reads it from disk).
    let description = computed(move || {
        (store.hooks().guide_pages)();
        settled.with(|p| {
            let (_, _, _, ch, p) = (*p)?;
            let catalog = (store.hooks().catalog)();
            program_description(&*catalog, ch, p)
        })
    });
    let favorite = move || {
        program
            .with(|p| p.map(|p| p.3))
            .is_some_and(|ch| (store.hooks().favorites_contains)(ch))
    };
    let live =
        move || program.with(|p| p.is_some_and(|(_, now, _, _, p)| p.airing(now) == Airing::Live));
    let single_playlist = computed(move || {
        (store.hooks().library_version)();
        (store.hooks().single_playlist_name)()
    });
    let channel = computed(move || program.with(|p| p.map(|p| p.3)));
    let labels = computed(move || {
        (store.hooks().data_version)();
        channel.get().map_or_else(
            || (String::new(), String::new()),
            |channel| {
                single_playlist.with(|playlist| {
                    let hooks = store.hooks();
                    let (name, source) =
                        channel_labels(&*(hooks.catalog)(), channel, playlist.as_deref());
                    ((hooks.channel_label)(name), source)
                })
            },
        )
    });
    let menu_label = computed(|| tr("More options").to_owned());
    let current_target = move || {
        program.with_untracked(|focused| {
            let (guide_data, _, _, ch, p) = (*focused)?;
            let catalog = (store.hooks().catalog)();
            let start = iptv_core::guide::unix_of(&*catalog, p.start);
            let end = iptv_core::guide::unix_of(&*catalog, p.end);
            Some(match catalog.channel_key(ch) {
                Some(key) => (Some(key), 0u64, 0usize, start, end),
                None => (None, guide_data, ch, start, end),
            })
        })
    };
    let held_target = stored(None::<Option<(Option<String>, u64, usize, i64, i64)>>);
    let open_program_menu = move || {
        if program.with(Option::is_some) && !(store.hooks().inline_order_open)() {
            touch.notify();
            // The program on screen, not a groups column step still owed.
            let hooks = store.hooks();
            (hooks.forgo_preview)();
            (hooks.open_menu)();
        }
    };
    view()
        .test_id("guide-header-details")
        .flex_1()
        // A compact header gives it less room than its lines want: clip them
        // (the header grows for the channel, title and times).
        .overflow_hidden()
        .gap(move || size.px(DETAILS_GAP))
        .child(when(
            move || store.facts().game_guide.is_some(),
            move || {
                crate::kit::ui_kit::body(size, move || {
                    store
                        .facts()
                        .game_guide
                        .map(|guide| guide.title.clone())
                        .unwrap_or_default()
                })
                .test_id("guide-game-title")
                .number_of_lines(3)
                .flex_shrink_0()
                .role(AccessibilityRole::Header)
            },
        ))
        .child(when(
            move || {
                store
                    .facts()
                    .game_guide
                    .is_some_and(|guide| guide.notice.is_some())
            },
            move || {
                crate::kit::ui_kit::body(size, move || {
                    store
                        .facts()
                        .game_guide
                        .and_then(|guide| guide.notice.clone())
                        .unwrap_or_default()
                })
                .test_id("guide-game-notice")
                .number_of_lines(2)
                .flex_shrink_0()
            },
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(move || size.px(TIMES_GAP))
                .child(
                    text(move || labels.with(|labels| labels.0.clone()))
                        .test_id("guide-header-channel")
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .font_family(SANS)
                        .font_weight(MEDIUM)
                        .text_size(move || size.text_px(HEADER_TIMES))
                        .text_color(rgb(BRIGHT_TEXT)),
                )
                .child(
                    text(move || if favorite() { "★" } else { "" })
                        .test_id("guide-header-favorite")
                        .flex_shrink_0()
                        .text_size(move || size.text_px(HEADER_TIMES))
                        .text_color(move || rgb(kit.with_theme(|t| t.accent.light))),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(move || size.px(TIMES_GAP))
                .child(dynamic(move || {
                    let menu_label = menu_label.get();
                    text(move || {
                        program.with(|p| {
                            p.map_or_else(String::new, |(_, _, _, ch, p)| {
                                crate::kit::listing_labels::history_title(
                                    crate::kit::listing_labels::listing(
                                        (store.hooks().catalog)().listing(ch, p),
                                    ),
                                    store.list_entry() == iptv_presentation::lists::RECENT,
                                )
                            })
                        })
                    })
                    .test_id("guide-header-program")
                    .on_press_down(move || {
                        held_target.with(|slot| *slot = Some(current_target()));
                    })
                    .on_press_up(move || {
                        held_target.with(|slot| *slot = None);
                    })
                    .on_long_press(move || {
                        if let Some(pressed) = held_target.with(Option::take)
                            && (pressed.is_none() || current_target() != pressed)
                        {
                            return;
                        }
                        open_program_menu();
                    })
                    .on_context_menu(move |_: &nsh_core::ContextMenuEvent| open_program_menu())
                    .accessibility_actions(vec![nsh_core::AccessibilityActionDef {
                        name: "longpress".into(),
                        label: Some(menu_label.into()),
                    }])
                    .on_accessibility_action(move |action: &str| {
                        if action == "longpress" {
                            open_program_menu();
                        }
                    })
                    .accessibility_elements_hidden(move || program.with(Option::is_none))
                    .flex_1()
                    .min_w(px(0.0))
                    .number_of_lines(1)
                    .font_family(SANS)
                    .font_weight(MEDIUM)
                    .text_size(move || size.text_px(HEADER_TITLE))
                    .text_color(rgb(WHITE))
                }))
                .child(
                    text(move || labels.with(|labels| labels.1.clone()))
                        .test_id("guide-header-source")
                        .flex_shrink_0()
                        .max_w(percentage(0.5))
                        .number_of_lines(1)
                        .text_right()
                        .font_family(SANS)
                        .text_size(move || size.text_px(HEADER_TIMES))
                        .text_color(secondary()),
                ),
        )
        .child(
            // Times, progress and minutes left wrap in compact windows.
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(move || size.px(TIMES_GAP))
                .child(
                    text(move || program.with(|p| p.map(|p| span(p.4)).unwrap_or_default()))
                        .max_w(percentage(1.0))
                        .number_of_lines(MAX_TIMES_LINES)
                        .font_family(SANS)
                        .text_size(move || size.text_px(HEADER_TIMES))
                        .text_color(rgb(BRIGHT_TEXT)),
                )
                .child(
                    view()
                        .w(move || {
                            px(if live() {
                                size.of(TIMES_PROGRESS_W)
                            } else {
                                0.0
                            })
                        })
                        .h(move || size.px(PROGRESS_H))
                        .rounded(move || size.px(PROGRESS_H / 2.0))
                        .bg(tint(WHITE, RESTING_ALPHA * 3))
                        .child(
                            view()
                                .h_full()
                                .rounded(move || size.px(PROGRESS_H / 2.0))
                                .w(move || {
                                    let done = program.with(|p| {
                                        p.map_or(0.0, |(_, now, _, _, p)| {
                                            iptv_presentation::player_info::ProgramTiming::in_guide(
                                                p, now,
                                            )
                                            .progress
                                        })
                                    });
                                    px(if live() {
                                        size.of(TIMES_PROGRESS_W) * done
                                    } else {
                                        0.0
                                    })
                                })
                                .bg(move || rgb(kit.with_theme(|t| t.accent.light))),
                        ),
                )
                .child(
                    text(move || {
                        program
                            .with(|p| p.map(|(_, now, _, _, p)| left(now, p)).unwrap_or_default())
                    })
                    .max_w(percentage(1.0))
                    .number_of_lines(MAX_TIMES_LINES)
                    .font_family(SANS)
                    .text_size(move || size.text_px(HEADER_TIMES))
                    .text_color(secondary()),
                ),
        )
        .child(
            text(move || description.get().unwrap_or_default())
                .number_of_lines(BODY_LINES)
                .font_family(SANS)
                .text_size(move || size.text_px(HEADER_BODY))
                .text_color(secondary()),
        )
}

/// The key stats line, in development only ([`debug_overlay`]).
fn key_stats(store: GuideStore) -> Option<Text> {
    debug_overlay().then(|| {
        text(move || {
            let s = (store.hooks().key_stats)();
            format!("keys {} · {} µs (max {})", s.keys, s.last_us, s.max_us)
        })
        .absolute()
        .bottom(px(PREVIEW_MARGIN))
        .right(px(PREVIEW_MARGIN))
        .pointer_events(PointerEvents::None)
        .opacity(move || {
            if (store.hooks().inline_order_open)() {
                0.0_f32
            } else {
                1.0_f32
            }
        })
        .text_size(px(11.0))
        .text_color(tint(WHITE, 0x60))
    })
}

/// The key-timing line in the header is for development: debug builds, or
/// `IPTV_RS_DEBUG_OVERLAY` set (not empty, not `0`). The log line in
/// `input.rs` stays in every build (`tools/perf-android.sh` reads it).
pub fn debug_overlay() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        overlay_wanted(
            cfg!(debug_assertions),
            std::env::var("IPTV_RS_DEBUG_OVERLAY").ok().as_deref(),
        )
    })
}

fn overlay_wanted(debug_build: bool, env: Option<&str>) -> bool {
    debug_build || env.is_some_and(|v| !v.is_empty() && v != "0")
}

pub(crate) fn header(store: GuideStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let program = focused_program(store);
    header_shell(store, kit, touch, size, move || {
        details(store, kit, touch, program, settled(store, program), size).into_element()
    })
}

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mixed_header(
    render: Prop<Option<Renderer<model::pilot::GuideSurface>>>,
    bind: impl FnOnce(model::Model) -> Memo<model::pilot::GuideHeaderFrame>,
    ruler: model::RulerBinding,
    hidden: impl Fn() -> bool + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
) -> (AnyElement, Memo<Option<model::pilot::GuideSurface>>) {
    let size = Scale::new();
    let program = focused_program(store);
    let settled = settled(store, program);
    let hidden_memo = computed(hidden);
    let covered_memo = computed(covered);
    let keys_shown = computed(move || kit.keys_shown());
    let accent_light = computed(move || kit.with_theme(|t| t.accent.light));
    let ruler_date_color = computed(move || kit.with_theme(|t| t.guide().ruler_date));
    let model = model::Model::mount(
        store,
        program,
        settled,
        hidden_memo,
        covered_memo,
        keys_shown,
        accent_light,
        ruler_date_color,
        ruler,
    );
    let frame = bind(model);
    let lease = computed(move || {
        frame.with(|frame| {
            (frame.visible && frame.mount != 0).then_some(model::pilot::GuideSurface {
                surface: frame.surface,
                mount: frame.mount,
            })
        })
    });
    model.place_lineup(lease);
    let header = header_shell(store, kit, touch, size, move || {
        when(
            move || render.get().is_some(),
            move || {
                dynamic(move || {
                    let render = render.get()?;
                    let surface = lease.get()?;
                    Some(
                        render
                            .render(surface.key(), surface)
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_hidden(),
                    )
                })
            },
        )
        .otherwise(move || details(store, kit, touch, program, settled, size))
        .into_element()
    });
    (header.into_element(), lease)
}

fn focused_program(store: GuideStore) -> Memo<Focused> {
    computed(move || {
        let version = (store.hooks().guide_data)();
        let view = (store.hooks().list_view)();
        let f = store.focus();
        let p = f.program(&view);
        let channel = view.channel(f.channel)?;
        if store.facts().game_guide.is_some() && !(store.hooks().game_guide_includes)(channel, p) {
            return None;
        }
        Some((version, f.now, f.channel, channel, p))
    })
}

fn header_shell(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    details_body: impl Fn() -> AnyElement + Copy + 'static,
) -> impl IntoElement {
    // A compact portrait window stacks the program under a preview as wide
    // as the window (`GuideHeader::stacked`); the player under the preview
    // is resized with it, as for any other arrangement.
    let stacked = computed(move || (store.hooks().guide_header)().stacked());
    view()
        .test_id("guide-header")
        .pt_safe_area()
        .accessibility_elements_hidden(move || (store.hooks().guide_order_open)())
        .pointer_events(move || (store.hooks().guide_chrome_pointer_events)())
        .bg(move || (store.hooks().surface_bg)(kit.with_theme(|t| t.background.window)))
        .child(
            view()
                .h(move || px((store.hooks().guide_header)().height))
                .p(px(PREVIEW_MARGIN))
                .child(
                    when(stacked, move || {
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .gap(move || px((store.hooks().guide_header)().stack_gap))
                            .child(preview(store, kit, touch, size))
                            .child(details_body())
                    })
                    .otherwise(move || {
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .flex_row()
                            .gap(move || size.px(COLUMN_GAP))
                            .child(preview(store, kit, touch, size))
                            .child(details_body())
                    }),
                )
                .children(key_stats(store))
                .child(preview_ring(store, kit))
                .child(when(
                    move || corner_back_shown(store, kit),
                    move || corner_back(store, kit, touch, size),
                )),
        )
}

/// Whether the guide's ‹ shows: on pointer and touch devices, until the rail
/// (the top of the chain) is open.
fn corner_back_shown(store: GuideStore, kit: Kit) -> bool {
    kit.back_controls()
        && (store.hooks().mode)() != ViewMode::Fullscreen
        && store.focus().layout_pane() != Pane::Rail
}

use crate::kit::ui_kit::corner_back_left;

/// A pointer or touch route to the left columns, over the preview where
/// the full-screen player keeps its ‹: one step of the chain a remote's
/// Back and Left walk, the guide to its groups, the groups to the rail
/// with its names (Search, Settings).
fn corner_back(store: GuideStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    use crate::kit::{
        fonts::{CAPTION, text_width},
        ui_kit::{TOUCH, back_chevron},
    };
    let groups = move || store.focus().layout_pane() == Pane::Guide;
    let label = move || {
        if store.facts().game_guide.is_some() {
            tr("Back")
        } else if groups() {
            tr("Groups")
        } else {
            tr("Menu")
        }
    };
    let left =
        move || corner_back_left(safe_area().left.0, (store.hooks().guide_header)().preview.0);
    // Keep the same 48-point chevron target on narrow previews. Add the
    // destination only when it fits without covering the preview center.
    let caption = computed(move || {
        let (width, height) = (store.hooks().guide_header)().preview;
        if store.facts().game_guide.is_some() || height < 2.0 * TOUCH {
            return false;
        }
        let extra = text_width(size, CAPTION, SANS, 500)(label()) + 14.0;
        left() + TOUCH + extra <= PREVIEW_MARGIN + width / 2.0
            && size.text_scaled(CAPTION) * font_scale() <= TOUCH / 1.5
    });
    view()
        .test_id("guide-corner-back")
        .absolute()
        .left(move || px(left()))
        .top(px(16.0))
        .child(
            view()
                .role(AccessibilityRole::Button)
                .label(move || label().to_owned())
                .h(px(TOUCH))
                .flex_row()
                .items_center()
                .rounded(px(TOUCH / 2.0))
                .bg(move || tint(kit.with_theme(|t| t.background.panel), 0xE0))
                .on_press(move || {
                    touch.notify();
                    if groups() || store.facts().game_guide.is_some() {
                        (store.hooks().open_groups)();
                    } else {
                        (store.hooks().open_rail)();
                    }
                })
                .child(
                    view()
                        .size(px(TOUCH))
                        .items_center()
                        .justify_center()
                        .child(
                            svg(back_chevron())
                                .size(px((TOUCH * 0.55).round()))
                                .text_color(rgb(WHITE)),
                        ),
                )
                .child(when(
                    move || caption.get(),
                    move || {
                        text(label)
                            .font_family(SANS)
                            .font_weight(MEDIUM)
                            .text_size(move || size.text_px(CAPTION))
                            .text_color(rgb(WHITE))
                            .number_of_lines(1)
                            .pr(px(14.0))
                    },
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::overlay_wanted;

    #[test]
    fn the_corner_back_clears_a_leading_inset_inside_the_preview() {
        use super::corner_back_left;
        // No inset, or one inside the preview's margin: where it always was.
        assert_eq!(corner_back_left(0.0, 300.0), 20.0);
        assert_eq!(corner_back_left(12.0, 300.0), 20.0);
        // An iPad window's controls: only the part over the preview counts.
        assert_eq!(corner_back_left(65.0, 300.0), 73.0);
        // A large inset beside a narrow preview: the ‹ stays inside it.
        assert_eq!(corner_back_left(120.0, 114.0), 12.0 + 114.0 - 48.0);
    }

    #[test]
    fn the_key_timing_line_is_for_development_only() {
        assert!(!overlay_wanted(false, None), "release builds hide it");
        assert!(!overlay_wanted(false, Some("")));
        assert!(!overlay_wanted(false, Some("0")));
        assert!(overlay_wanted(false, Some("1")), "unless asked for");
        assert!(overlay_wanted(true, None), "debug builds show it");
    }
}

/// Description lookup shared by the header and selected-program Details.
pub(crate) fn program_description(
    schedule: &dyn iptv_core::guide::Schedule,
    channel: usize,
    program: Program,
) -> Option<String> {
    if let Some(combined) = schedule
        .as_any()
        .and_then(|schedule| schedule.downcast_ref::<iptv_guide::combined::CombinedSchedule>())
    {
        combined.description(channel, program)
    } else {
        schedule
            .as_any()
            .and_then(|schedule| schedule.downcast_ref::<iptv_guide::EpgSchedule>())
            .and_then(|schedule| schedule.description(channel, program))
    }
}

#[cfg(test)]
mod description_regressions {
    use super::program_description;
    use iptv_core::guide::Schedule;
    use iptv_epg::{
        ChannelKey, EpgRef, FeedId, GuideStore, MatchKind, ProgramData, SourceBuilder, StoreOptions,
    };
    use iptv_guide::{
        EpgSchedule, GuideChannel,
        combined::{CombinedSchedule, SourceSchedule},
    };
    use std::rc::Rc;

    #[test]
    fn only_todays_ruler_includes_the_live_clock() {
        use crate::kit::clock::{date_only, time_only};
        use iptv_core::guide::unix_of;
        let guide = schedule(1_700_000_000, None);
        let now = unix_of(&guide, 0);
        assert_eq!(
            super::ruler_label(&guide, 0, 0),
            format!("{}  {}", date_only(now), time_only(now))
        );
        for shown in [-2880, 2880] {
            assert_eq!(
                super::ruler_label(&guide, shown, 0),
                date_only(unix_of(&guide, shown))
            );
        }
    }

    fn schedule(now: i64, description: Option<&str>) -> EpgSchedule {
        let key = ChannelKey::new("synthetic-shared-key");
        let mut builder = SourceBuilder::new(
            FeedId(1),
            0,
            StoreOptions {
                store_descriptions: true,
                ..Default::default()
            },
            now,
        );
        builder.push_data(
            "synthetic-epg",
            &ProgramData {
                start: 1_800_000_000 - 1800,
                stop: Some(1_800_000_000 + 1800),
                title: "Synthetic selected program",
                desc: description,
                ..Default::default()
            },
        );
        let mut store = GuideStore::new();
        store.replace_source(builder.finish());
        store.set_matches(std::collections::HashMap::from([(
            key.clone(),
            vec![EpgRef {
                source: FeedId(1),
                epg_id: "synthetic-epg".into(),
                kind: MatchKind::TvgId,
            }],
        )]));
        EpgSchedule::new(
            vec![(
                "Synthetic group".into(),
                vec![GuideChannel {
                    key,
                    name: "Synthetic channel".into(),
                    number: 1,
                    catchup_days: 0,
                }],
            )],
            store,
            now,
        )
    }
    #[test]
    fn descriptions_follow_selected_source_program_and_empty_data() {
        let now = 1_800_000_000;
        let first = Rc::new(schedule(now, Some("Synthetic amber description")));
        let second = Rc::new(schedule(now + 3600, Some("Synthetic birch description")));
        let selected = first.program_at(0, 0);
        assert_eq!(
            program_description(&*first, 0, selected).as_deref(),
            Some("Synthetic amber description")
        );
        let combined = CombinedSchedule::new(
            vec![
                SourceSchedule {
                    id: 1,
                    name: "Synthetic first".into(),
                    schedule: first,
                },
                SourceSchedule {
                    id: 2,
                    name: "Synthetic second".into(),
                    schedule: second,
                },
            ],
            now,
        );
        for (channel, expected) in [
            (0, "Synthetic amber description"),
            (1, "Synthetic birch description"),
        ] {
            assert_eq!(
                program_description(&combined, channel, combined.program_at(channel, 0)).as_deref(),
                Some(expected)
            );
        }
        let empty = schedule(now, None);
        assert_eq!(program_description(&empty, 0, empty.program_at(0, 0)), None);
        assert_eq!(program_description(&empty, 9, selected), None);
    }

    #[test]
    fn channel_labels_keep_channel_name_clean_and_format_playlist_separately() {
        let now = 1_800_000_000;
        let first = Rc::new(schedule(now, None));
        let second = Rc::new(schedule(now, None));
        assert_eq!(
            super::channel_labels(&*first, 0, Some("Single playlist")),
            (
                "Synthetic channel".to_owned(),
                "Single playlist · Synthetic group".to_owned()
            )
        );
        assert_eq!(
            super::channel_labels(&*first, 0, Some("")),
            ("Synthetic channel".to_owned(), "Synthetic group".to_owned())
        );
        let ungrouped = EpgSchedule::new(
            vec![(
                String::new(),
                vec![GuideChannel {
                    key: ChannelKey::new("synthetic-ungrouped"),
                    name: "Synthetic ungrouped".into(),
                    number: 1,
                    catchup_days: 0,
                }],
            )],
            GuideStore::new(),
            now,
        );
        assert_eq!(
            super::channel_labels(&ungrouped, 0, Some("Single playlist")),
            (
                "Synthetic ungrouped".to_owned(),
                "Single playlist".to_owned()
            )
        );
        let combined = CombinedSchedule::new(
            vec![
                SourceSchedule {
                    id: 1,
                    name: "Synthetic first".into(),
                    schedule: first,
                },
                SourceSchedule {
                    id: 2,
                    name: "Synthetic second".into(),
                    schedule: second,
                },
            ],
            now,
        );
        assert_eq!(
            super::channel_labels(&combined, 0, None),
            (
                "Synthetic channel".to_owned(),
                "Synthetic first · Synthetic group".to_owned()
            )
        );
        assert_eq!(
            super::channel_labels(&combined, 1, None),
            (
                "Synthetic channel".to_owned(),
                "Synthetic second · Synthetic group".to_owned()
            )
        );
        let collapsed = combined.with_collapsed_sources([1]);
        assert_eq!(
            super::channel_labels(&collapsed, 0, None),
            (
                "Synthetic channel".to_owned(),
                "Synthetic first · Synthetic group".to_owned()
            )
        );
        assert_eq!(
            super::channel_labels(&collapsed, 9, None),
            (String::new(), String::new())
        );
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn mixed_header_reacts_to_runtime_renderer_replacement_and_native_fallback() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
        use crate::stores::guide::{GuideHooks, GuideStore};
        use crate::test_support::headless::Headless;
        use iptv_presentation::lists::ChannelList;
        use nsh_core::prelude::*;

        #[component]
        fn HeaderSwapFixture() -> impl IntoElement {
            let now = 1_800_000_000;
            let schedule = Rc::new(EpgSchedule::new(
                vec![(
                    "News".into(),
                    vec![GuideChannel {
                        key: ChannelKey::new("ch-1"),
                        name: "Synthetic Channel One".into(),
                        number: 1,
                        catchup_days: 0,
                    }],
                )],
                iptv_epg::GuideStore::new(),
                now,
            ));
            let list = Rc::new(ChannelList::new(0, vec![0]));
            let schedule_for_view = Rc::clone(&schedule);
            let list_for_view = Rc::clone(&list);
            let store = GuideStore::new(
                list,
                GuideHooks {
                    catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                    list_view: Rc::new(move || {
                        iptv_presentation::lists::ListView::new(
                            Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                            Rc::clone(&list_for_view),
                        )
                    }),
                    ..GuideHooks::default()
                },
            );
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});
            let r1 = Renderer::new(|s: &super::model::pilot::GuideSurface| {
                view()
                    .test_id("tsx-guide-header-v1")
                    .child(text(format!("v1:surface:{}", s.surface)))
            });
            let r2 = Renderer::new(|s: &super::model::pilot::GuideSurface| {
                view()
                    .test_id("tsx-guide-header-v2")
                    .child(text(format!("v2:surface:{}", s.surface)))
            });
            let active = signal(0u8);
            let r1_for_prop = r1.clone();
            let r2_for_prop = r2.clone();
            let prop = Prop::bind(move || match active.get() {
                0 => Some(r1_for_prop.clone()),
                1 => Some(r2_for_prop.clone()),
                _ => None,
            });
            let (header_el, _lease) = super::mixed_header(
                prop,
                move |m| crate::mixed::bind_guide_header(1, m, touch),
                super::model::RulerBinding::new(),
                || false,
                || false,
                store,
                kit,
                touch,
            );
            view()
                .w(px(1280.0))
                .h(px(400.0))
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .child(
                            text("swap-v2")
                                .test_id("swap-v2")
                                .on_press(move || active.set(1)),
                        )
                        .child(
                            text("swap-native")
                                .test_id("swap-native")
                                .on_press(move || active.set(2)),
                        )
                        .child(
                            text("swap-v1")
                                .test_id("swap-v1")
                                .on_press(move || active.set(0)),
                        ),
                )
                .child(header_el)
        }

        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<HeaderSwapFixture>());
        let mut app = Headless::start_controlled(config).unwrap();

        // 1. Initial mounted renderer v1.
        app.wait_for("id:tsx-guide-header-v1 >> text:v1:surface:1")
            .unwrap();
        assert!(!app.screen().matches("id:tsx-guide-header-v2").unwrap());

        // 2. Runtime replacement Some(r1) -> Some(r2) updates immediately.
        app.press("id:swap-v2").unwrap();
        app.wait_for("id:tsx-guide-header-v2 >> text:v2:surface:1")
            .unwrap();
        assert!(!app.screen().matches("id:tsx-guide-header-v1").unwrap());

        // 3. Runtime removal Some(r2) -> None falls back to native details immediately.
        app.press("id:swap-native").unwrap();
        app.wait_for("text:Synthetic Channel One").unwrap();
        assert!(!app.screen().matches("id:tsx-guide-header-v2").unwrap());

        // 4. Runtime re-mount None -> Some(r1) restores renderer v1.
        app.press("id:swap-v1").unwrap();
        app.wait_for("id:tsx-guide-header-v1 >> text:v1:surface:1")
            .unwrap();
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn the_lineup_covers_mounted_native_rows_and_a_press_or_failure_brings_them_back() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
        use crate::stores::guide::{GuideHooks, GuideStore};
        use crate::test_support::headless::Headless;
        use iptv_presentation::lists::ChannelList;
        use nsh_core::prelude::*;

        #[component]
        fn LineupFixture() -> impl IntoElement {
            let schedule = Rc::new(EpgSchedule::new(
                vec![(
                    "News".into(),
                    vec![GuideChannel {
                        key: ChannelKey::new("ch-1"),
                        name: "Synthetic Channel One".into(),
                        number: 1,
                        catchup_days: 0,
                    }],
                )],
                iptv_epg::GuideStore::new(),
                1_800_000_000,
            ));
            let list = Rc::new(ChannelList::new(0, vec![0]));
            let schedule_for_view = Rc::clone(&schedule);
            let list_for_view = Rc::clone(&list);
            let allowed = signal(true);
            let store = GuideStore::new(
                list,
                GuideHooks {
                    catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                    list_view: Rc::new(move || {
                        iptv_presentation::lists::ListView::new(
                            Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                            Rc::clone(&list_for_view),
                        )
                    }),
                    parental_allows: Rc::new(move |_| allowed.get()),
                    ..GuideHooks::default()
                },
            );
            let input = signal(crate::Input::Keys);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            // As in the app: a press puts it in pointer input.
            let touch = TouchHook::new(move || input.set(crate::Input::Pointer));
            let wanted = signal(false);
            let binding = super::model::RulerBinding::new();
            let (header, _lease) = super::mixed_header(
                Prop::bind(|| None),
                move |model| {
                    model.host_lineup(
                        Prop::bind(|| {
                            Some(Renderer::new(|_: &super::model::pilot::GuideSurface| {
                                view().test_id("tsx-guide-lineup").child(text("lineup"))
                            }))
                        }),
                        computed(move || wanted.get()),
                        computed(|| false),
                        computed(|| false),
                        computed(|| 0.0),
                    );
                    crate::mixed::bind_guide_header(1, model, touch)
                },
                binding,
                || false,
                || false,
                store,
                kit,
                touch,
            );
            let switch = |name: &'static str, on: Signal<bool>| {
                text(name)
                    .test_id(name)
                    .on_press(move || on.set(!on.get_untracked()))
            };
            view()
                .w(px(1280.0))
                .h(px(720.0))
                .child(
                    view()
                        .flex_row()
                        .child(switch("toggle-wanted", wanted))
                        .child(switch("toggle-allowed", allowed))
                        .child(
                            text("use-keys")
                                .test_id("use-keys")
                                .on_press(move || input.set(crate::Input::Keys)),
                        ),
                )
                .child(header)
                .child(crate::guide::grid::mixed_guide(
                    computed(|| false),
                    computed(|| false),
                    Some(binding),
                    None,
                    store,
                    kit,
                    touch,
                    element_ref(),
                ))
        }

        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<LineupFixture>());
        let mut app = Headless::start_controlled(config).unwrap();
        let rows = "id:guide-timeline";
        let layer = "id:guide-lineup-layer";
        let gone = std::time::Duration::from_secs(5);

        app.wait_for(rows).unwrap();
        assert!(!app.screen().matches(layer).unwrap());
        let mounted = app.screen().id(rows).unwrap();

        app.press("id:toggle-wanted").unwrap();
        app.wait_for("id:guide-lineup-layer >> id:tsx-guide-lineup")
            .unwrap();

        // JavaScript failed or was switched off.
        app.press("id:toggle-wanted").unwrap();
        app.wait_for_gone(layer, gone).unwrap();
        app.press("id:toggle-wanted").unwrap();
        app.wait_for(layer).unwrap();

        // The focused channel is locked: no focus to draw, so native rows.
        app.press("id:toggle-allowed").unwrap();
        app.wait_for_gone(layer, gone).unwrap();
        app.press("id:toggle-allowed").unwrap();
        app.wait_for(layer).unwrap();

        // A press on it gives the pointer the native rows, until the next key.
        app.press(layer).unwrap();
        app.wait_for_gone(layer, gone).unwrap();
        app.press("id:use-keys").unwrap();
        app.wait_for(layer).unwrap();

        app.press("id:toggle-wanted").unwrap();
        app.wait_for_gone(layer, gone).unwrap();
        assert_eq!(app.screen().id(rows).unwrap(), mounted);
    }

    #[test]
    fn native_guide_header_guards_stale_long_press_and_reorder_preview() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
        use crate::stores::guide::{GuideHooks, GuideStore};
        use crate::test_support::headless::Headless;
        use iptv_presentation::lists::ChannelList;
        use nsh_core::prelude::*;

        #[component]
        fn NativeHeaderGuardFixture() -> impl IntoElement {
            let now = 1_800_000_000;
            let schedule = Rc::new(EpgSchedule::new(
                vec![(
                    "News".into(),
                    vec![
                        GuideChannel {
                            key: ChannelKey::new("ch-1"),
                            name: "Channel One".into(),
                            number: 1,
                            catchup_days: 0,
                        },
                        GuideChannel {
                            key: ChannelKey::new("ch-2"),
                            name: "Channel Two".into(),
                            number: 2,
                            catchup_days: 0,
                        },
                    ],
                )],
                iptv_epg::GuideStore::new(),
                now,
            ));
            let list = Rc::new(ChannelList::new(0, vec![0, 1]));
            let schedule_for_view = Rc::clone(&schedule);
            let list_for_view = Rc::clone(&list);
            let guide_order_open = signal(false);
            let inline_order_open = signal(false);
            let menu_opens = signal(0usize);
            let fullscreen_opens = signal(0usize);
            let playing = signal(false);
            let store = GuideStore::new(
                list,
                GuideHooks {
                    catalog: Rc::new(move || Rc::clone(&schedule) as Rc<dyn Schedule>),
                    list_view: Rc::new(move || {
                        iptv_presentation::lists::ListView::new(
                            Rc::clone(&schedule_for_view) as Rc<dyn Schedule>,
                            Rc::clone(&list_for_view),
                        )
                    }),
                    guide_order_open: Rc::new(move || guide_order_open.get()),
                    inline_order_open: Rc::new(move || inline_order_open.get()),
                    has_active_playback: Rc::new(move || playing.get()),
                    open_menu: Rc::new(move || {
                        menu_opens.set(menu_opens.get_untracked() + 1);
                    }),
                    enter_fullscreen: Rc::new(move || {
                        fullscreen_opens.set(fullscreen_opens.get_untracked() + 1);
                    }),
                    ..GuideHooks::default()
                },
            );
            let store_for_move = store;
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});

            view()
                .w(px(1280.0))
                .h(px(400.0))
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .gap(px(12.0))
                        .child(text(move || format!("menu-opens:{}", menu_opens.get())))
                        .child(text(move || {
                            format!("fullscreen-opens:{}", fullscreen_opens.get())
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .gap(px(12.0))
                        .child(
                            text("play")
                                .test_id("toggle-playback")
                                .on_press(move || playing.set(!playing.get())),
                        )
                        .child(text("focus-ch2").test_id("focus-ch2").on_press(move || {
                            let view = (store_for_move.hooks().list_view)();
                            store_for_move.command(
                                crate::stores::guide::GuideCommand::ShowChannel { row: 1, view },
                            );
                        }))
                        .child(
                            text("toggle-guide-order")
                                .test_id("toggle-guide-order")
                                .on_press(move || guide_order_open.set(!guide_order_open.get())),
                        )
                        .child(
                            text("toggle-inline-order")
                                .test_id("toggle-inline-order")
                                .on_press(move || inline_order_open.set(!inline_order_open.get())),
                        ),
                )
                .child(super::header(store, kit, touch))
        }

        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<
            NativeHeaderGuardFixture,
        >());
        let mut app = Headless::start_controlled(config).unwrap();

        app.wait_for("id:guide-header-program").unwrap();
        let hint = "id:guide-preview >> text:Choose an available channel";
        app.wait_for(hint).unwrap();
        assert!(
            app.screen()
                .accessibility_state("id:guide-preview")
                .unwrap()
                .disabled
        );
        let program_id = app.screen().id("id:guide-header-program").unwrap();

        // 1. PressDown on channel 0 -> focus moves to channel 1 -> LongPress is rejected.
        app.engine().control().dispatch_event(
            program_id,
            nsh_core::EventKind::PressDown,
            nsh_core::EventPayload::None,
        );
        app.settle();
        app.press("id:focus-ch2").unwrap();
        app.wait_for("text:Channel Two").unwrap();
        app.engine().control().dispatch_event(
            program_id,
            nsh_core::EventKind::LongPress,
            nsh_core::EventPayload::None,
        );
        app.settle();
        assert!(
            app.screen().matches("text:menu-opens:0").unwrap(),
            "mid-hold focus change must reject native guide-header-program LongPress"
        );

        // 2. Fresh PressDown + LongPress on channel 1 opens menu.
        app.engine().control().dispatch_event(
            program_id,
            nsh_core::EventKind::PressDown,
            nsh_core::EventPayload::None,
        );
        app.settle();
        app.engine().control().dispatch_event(
            program_id,
            nsh_core::EventKind::LongPress,
            nsh_core::EventPayload::None,
        );
        app.settle();
        app.wait_for("text:menu-opens:1").unwrap();

        // Browsing alone leaves the guide waiting for an explicit choice.
        app.wait_for(hint).unwrap();
        app.press("id:toggle-playback").unwrap();
        app.wait_for("label:Back to the player").unwrap();
        assert!(!app.screen().matches(hint).unwrap());

        // 3. guide-preview press is blocked while guide_order_open or inline_order_open is true.
        app.press("id:toggle-guide-order").unwrap();
        app.press("id:guide-preview").unwrap();
        assert!(app.screen().matches("text:fullscreen-opens:0").unwrap());

        app.press("id:toggle-guide-order").unwrap();
        app.press("id:toggle-inline-order").unwrap();
        app.press("id:guide-preview").unwrap();
        assert!(app.screen().matches("text:fullscreen-opens:0").unwrap());

        app.press("id:toggle-inline-order").unwrap();
        app.press("id:guide-preview").unwrap();
        app.wait_for("text:fullscreen-opens:1").unwrap();

        app.press("id:toggle-playback").unwrap();
        app.wait_for(hint).unwrap();
    }
}
