//! Multiview on screen (`multiview.rs` runs it): over each tile's video a
//! frame (the active tile's a thin light outline: the focus is on it), its
//! channel (with ⏸ while paused, and with two or more tiles a speaker on
//! the heard one, a muted speaker on the others: focus never moves the
//! sound, #135) and its own waiting or error state with
//! Retry; the pointer chrome and the key hint (`multiview_view/chrome.rs`);
//! a tile's menu as a panel at the right edge (`multiview_view/menu.rs`),
//! with no backdrop over the tiles; and the connection warning, centered
//! over a dimmed screen. There are only tiles: no empty or "add" cells.
//! Taps go to the tiles and menu items, a long press on a tile enlarges or
//! reduces it; the video surfaces are below (`video.rs`). On a detour (a
//! tile watched full screen) none of this shows.

use crate::kit::i18n::{tr, trf};

mod chrome;
pub(crate) use chrome::Controls;
#[cfg(feature = "mixed-screens")]
pub(crate) use chrome::mixed as mixed_controls;
mod menu;
#[cfg(feature = "mixed-screens")]
pub(crate) use menu::mixed as mixed_menu;
pub(crate) use menu::rows as menu_rows;

use iptv_presentation::heard::Player;
use iptv_presentation::multiview::{Dialog, WARNING_CHOICES, WarningChoice};

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{OSD_DETAIL, OSD_TEXT, OSD_TITLE};
use crate::kit::presentation::{DisplayRow, Finish, finish, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::icons::{self, Icon};
use crate::stores::multiview::{MultiviewStore, State, SurfaceStatusFact};
use crate::theme::{FOCUS_ALPHA, RADIUS, RADIUS_LARGE, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
const PANEL_ALPHA: u8 = 0xE0;
/// The active tile's outline is thin and bright. The others keep a clear
/// one as wide, so no tile's content moves when the focus does.
const FRAME: f32 = 2.0;
const FRAME_COLOR: u32 = 0x9F9F9F;
/// A held press enlarges a tile after this long, ms.
const LONG_PRESS_MS: f32 = 800.0;

fn warning_label(choice: WarningChoice) -> &'static str {
    match choice {
        WarningChoice::Ok => tr("OK"),
    }
}

fn with_state<T>(store: MultiviewStore, f: impl FnOnce(&State) -> T) -> Option<T> {
    store.state().as_ref().map(f)
}

/// Why no more tiles fit, while none does.
fn device_limit(m: &State) -> Option<String> {
    (!m.can_add()).then(|| {
        trf(
            "This device plays up to {count} at once",
            &[("count", m.limits().decoders.into())],
        )
    })
}

/// What a tile shows over its video.
#[derive(Clone, Debug, PartialEq)]
enum TileStatus {
    Playing,
    Waiting(String),
    Failed {
        message: String,
        allow_downgrade: bool,
    },
}

fn tile_status(store: MultiviewStore, surface: usize) -> TileStatus {
    match (store.hooks().surface_status)(surface) {
        SurfaceStatusFact::Playing => TileStatus::Playing,
        SurfaceStatusFact::Waiting(w) => {
            TileStatus::Waiting(crate::kit::playback_words::waiting_text(&w))
        }
        SurfaceStatusFact::Failed {
            kind,
            account_limit,
        } => TileStatus::Failed {
            allow_downgrade: kind == iptv_core::playback::ErrorKind::HttpsDowngrade,
            message: crate::kit::playback_words::failure_message(&kind, false, account_limit),
        },
    }
}

pub(super) fn tile_allows_downgrade(store: MultiviewStore, surface: usize) -> bool {
    matches!(
        tile_status(store, surface),
        TileStatus::Failed {
            allow_downgrade: true,
            ..
        }
    )
}

fn dialog_is(store: MultiviewStore, f: impl Fn(&Dialog) -> bool) -> bool {
    with_state(store, |m| m.dialog().is_some_and(&f)).unwrap_or(false)
}

pub fn layer(
    store: MultiviewStore,
    kit: Kit,
    touch: TouchHook,
    controls: Controls,
    menu_rows: impl Fn(Scale) -> Vec<AnyElement> + Clone + 'static,
) -> impl IntoElement {
    let style = finish();
    let open = move || store.is_open();
    // Tile handlers capture a slot. Retire the overlay and its pending gestures
    // if the tile moves, its slot is reused, or its channel changes in place.
    let tiles = move || {
        with_state(store, |m| {
            m.tiles()
                .iter()
                .enumerate()
                .map(|(index, tile)| (index, tile.id(), tile.channel))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
    };
    view()
        .test_id("multiview-ui")
        .accessibility_elements_hidden(move || !open() || (store.hooks().covered)())
        .absolute()
        .inset_0()
        .pointer_events(move || {
            if open() {
                PointerEvents::BoxNone
            } else {
                PointerEvents::None
            }
        })
        .child(when(open, move || {
            let controls = controls.bind(store);
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .child(each(
                    tiles,
                    |key| *key,
                    move |key, _| tile(store, kit, touch, key.get().0, controls, style),
                ))
                .child(chrome::toolbar(store, kit, controls))
                .child(chrome::hint(store, kit, controls))
                .child(when(
                    move || dialog_is(store, |d| matches!(d, Dialog::Options { .. })),
                    {
                        let rows = menu_rows.clone();
                        move || menu::panel(kit, &rows)
                    },
                ))
                .child(when(
                    move || dialog_is(store, |d| matches!(d, Dialog::Warning { .. })),
                    move || warning(store, kit, style),
                ))
        }))
}

// Paint only the visible text. Native parents retain the hit targets, tile
// identity, focus rings and the layout of the pause and speaker controls.
fn tile_label(role: &'static str, title: impl Fn() -> String + Copy + 'static) -> AnyElement {
    paint(
        move || DisplayRow {
            role: role.into(),
            title: title(),
            font_size: OSD_DETAIL,
            ..Default::default()
        },
        move || text(title).text_size(px(OSD_DETAIL)).text_color(rgb(WHITE)),
    )
}

/// Tile `index`: its frame, status, channel and pause mark, and its
/// pointer buttons.
fn tile(
    store: MultiviewStore,
    kit: Kit,
    touch: TouchHook,
    index: usize,
    controls: chrome::Mounted,
    style: Finish,
) -> impl IntoElement {
    let rect = move || (store.hooks().tile_rect)(index).unwrap_or((0.0, 0.0, 0.0, 0.0));
    let surface = move || with_state(store, |m| m.tiles().get(index).map(|t| t.surface)).flatten();
    let channel = move || with_state(store, |m| m.tiles().get(index).map(|t| t.channel)).flatten();
    let protect = move || (store.hooks().score_privacy)();
    let active = move || with_state(store, |m| m.active_index() == index).unwrap_or(false);
    let paused = move || {
        with_state(store, |m| m.tiles().get(index).is_some_and(|t| t.paused)).unwrap_or(false)
    };
    let several = move || with_state(store, |m| m.tiles().len() > 1).unwrap_or(false);
    // Heard: this tile's sound is on, as the one owner of the sound says.
    let heard = move || {
        with_state(store, |m| m.tiles().get(index).map(|t| t.id()))
            .flatten()
            .is_some_and(|id| (store.hooks().sound_on)(Player::Tile(id)))
    };
    let panel = move || {
        tint(
            style.panel(kit.with_theme(|t| t.background.panel)),
            PANEL_ALPHA,
        )
    };
    let frame_color = rgb(style.focus(FRAME_COLOR));
    let sound_color = rgb(style.accent(WHITE));
    let status = move || surface().map_or(TileStatus::Playing, |s| tile_status(store, s));
    view()
        .test_id("multiview-tile")
        .role(AccessibilityRole::Button)
        .label(move || {
            let name = channel().map_or_else(
                || tr("Channels").to_owned(),
                |ch| {
                    crate::kit::listing_labels::channel_label(
                        &(store.hooks().channel_name)(ch),
                        None,
                        protect(),
                    )
                },
            );
            if several() && !heard() {
                trf("{channel} · muted", &[("channel", name.as_str().into())])
            } else {
                name
            }
        })
        .accessibility_state(move || AccessibilityState {
            selected: active(),
            ..Default::default()
        })
        .accessibility_elements_hidden(move || {
            with_state(store, |state| state.dialog().is_some()).unwrap_or(false)
        })
        .absolute()
        .left(move || px(rect().0))
        .top(move || px(rect().1))
        .w(move || px(rect().2))
        .h(move || px(rect().3))
        .rounded(px(style.radius(RADIUS)))
        .border(px(FRAME))
        .border_color(move || {
            if active() {
                frame_color
            } else {
                tint(WHITE, 0)
            }
        })
        .items_center()
        .justify_center()
        .on_press(move || (store.hooks().tap)(index))
        .on_long_press(move || (store.hooks().long_press)(index))
        .long_press_delay(LONG_PRESS_MS)
        .child(when(
            move || matches!(status(), TileStatus::Waiting(_)),
            move || {
                let waiting = move || match status() {
                    TileStatus::Waiting(t) => t,
                    _ => String::new(),
                };
                view()
                    .role(AccessibilityRole::Text)
                    .label(waiting)
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(style.radius(RADIUS_LARGE)))
                    .bg(panel)
                    .pointer_events(PointerEvents::None)
                    .child(tile_label("multiview-waiting", waiting))
            },
        ))
        .child(when(
            move || matches!(status(), TileStatus::Failed { .. }),
            move || {
                let failure = move |consent| failure_card(store, kit, touch, surface, consent);
                when(
                    move || {
                        matches!(
                            status(),
                            TileStatus::Failed {
                                allow_downgrade: true,
                                ..
                            }
                        )
                    },
                    move || failure(true),
                )
                .otherwise(move || failure(false))
            },
        ))
        // The channel at the bottom left, ⏸ after it while the tile is paused.
        .child(
            view()
                .absolute()
                .left(px(8.0))
                .bottom(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(style.radius(RADIUS)))
                .bg(panel)
                // Only the speaker, a button, takes a press.
                .pointer_events(PointerEvents::BoxNone)
                .child({
                    let label = move || {
                        (store.hooks().guide_data)();
                        channel().map_or(String::new(), |ch| {
                            crate::kit::listing_labels::channel_label(
                                &(store.hooks().channel_name)(ch),
                                (store.hooks().channel_number)(ch),
                                protect(),
                            )
                        })
                    };
                    paint(
                        move || DisplayRow {
                            role: "multiview-badge-channel".into(),
                            title: label(),
                            font_size: OSD_DETAIL,
                            ..Default::default()
                        },
                        move || {
                            text(label)
                                .number_of_lines(1)
                                .text_size(px(OSD_DETAIL))
                                .text_color(rgb(WHITE))
                        },
                    )
                })
                .child(when(paused, || {
                    view()
                        .test_id("multiview-paused")
                        .role(AccessibilityRole::Text)
                        .label(move || tr("Paused"))
                        .pointer_events(PointerEvents::None)
                        .child(tile_label("multiview-paused", || "⏸".into()))
                }))
                // Which tiles are heard: their speaker, the others' muted.
                // A tap on it is Sound on / Sound off on this tile.
                .child(when(
                    move || several() && heard(),
                    move || {
                        let toggle = store.hooks().toggle_sound.clone();
                        view()
                            .test_id("multiview-heard")
                            .role(AccessibilityRole::Button)
                            .label(move || tr("Sound off"))
                            .on_press(move || toggle(index))
                            .child(
                                svg(icons::src(Icon::Volume))
                                    .size(px(OSD_DETAIL + 2.0))
                                    .text_color(sound_color),
                            )
                    },
                ))
                .child(when(
                    move || several() && !heard(),
                    move || {
                        let toggle = store.hooks().toggle_sound.clone();
                        view()
                            .test_id("multiview-muted")
                            .role(AccessibilityRole::Button)
                            .label(move || tr("Sound on"))
                            .on_press(move || toggle(index))
                            .child(
                                svg(icons::src(Icon::Muted))
                                    .size(px(OSD_DETAIL + 2.0))
                                    .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA)),
                            )
                    },
                )),
        )
        .child(chrome::tile_buttons(store, kit, index, controls))
}

// A downgrade retry changes a persistent security setting. Retire the old
// press target when the kind changes and keep the disclosure and consent
// wording together in native UI.
fn failure_card(
    store: MultiviewStore,
    kit: Kit,
    touch: TouchHook,
    surface: impl Fn() -> Option<usize> + Copy + 'static,
    consent: bool,
) -> impl IntoElement {
    let status = move || surface().map_or(TileStatus::Playing, |s| tile_status(store, s));
    let accent = move || kit.with_theme(|t| t.accent.main);
    let panel = move || tint(kit.with_theme(|t| t.background.panel), PANEL_ALPHA);
    let message = move || match status() {
        TileStatus::Failed {
            message,
            allow_downgrade,
        } if allow_downgrade == consent => message,
        _ => String::new(),
    };
    let action = move || {
        if consent {
            tr("Allow HTTPS to HTTP redirects")
        } else {
            tr("Try again")
        }
    };
    view()
        .items_center()
        .gap(px(8.0))
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(RADIUS_LARGE))
        .bg(panel)
        .child(
            view()
                .role(AccessibilityRole::Text)
                .label(message)
                .child(if consent {
                    text(message)
                        .text_size(px(OSD_DETAIL))
                        .text_color(rgb(WHITE))
                        .into_element()
                } else {
                    tile_label("multiview-error", message)
                }),
        )
        .child(
            view()
                .role(AccessibilityRole::Button)
                .label(action)
                .px(px(16.0))
                .py(px(6.0))
                .rounded(px(RADIUS))
                .bg(move || tint(accent(), FOCUS_ALPHA))
                .border(px(2.0))
                .border_color(move || rgb(kit.with_theme(|t| t.accent.light)))
                .child(if consent {
                    text(action)
                        .text_size(px(OSD_DETAIL))
                        .text_color(rgb(WHITE))
                        .into_element()
                } else {
                    tile_label("multiview-retry", move || action().to_owned())
                })
                .on_press(move || {
                    let Some(s) = surface() else { return };
                    let TileStatus::Failed {
                        allow_downgrade, ..
                    } = tile_status(store, s)
                    else {
                        return;
                    };
                    if allow_downgrade == consent {
                        touch.notify();
                        (store.hooks().retry_surface)(s);
                    }
                }),
        )
}

/// The warning's title, message, choices and which is focused.
fn warning_content(store: MultiviewStore) -> (String, String, usize) {
    let content = with_state(store, |m| match m.dialog() {
        Some(Dialog::Warning { allowed, focus }) => (
            trf(
                "{count, plural, one {Your account allows # stream at once} \
                 other {Your account allows # streams at once}}",
                &[("count", (*allowed).into())],
            ),
            tr("To watch more at once, raise Streams at once in Settings.").to_owned(),
            *focus,
        ),
        _ => (String::new(), String::new(), 0),
    });
    content.unwrap_or_default()
}

/// The connection warning, centered over a dimmed screen; its choices in
/// a row.
fn warning(store: MultiviewStore, kit: Kit, style: Finish) -> impl IntoElement {
    let content = computed(move || warning_content(store));
    let panel = move || tint(style.panel(kit.with_theme(|t| t.background.panel)), 0xF0);
    // Both label paths use light ink. Keep the dark fill and style the ring.
    let accent = move || kit.with_theme(|t| t.accent.main);
    let choice = move |i: usize| {
        let focused = move || kit.keys_shown() && content.with(|c| c.2 == i);
        let label = warning_label(WARNING_CHOICES[i]);
        view()
            .role(AccessibilityRole::Button)
            .label(label)
            .border(px(2.0))
            .border_color(move || {
                tint(
                    style.focus(kit.with_theme(|t| t.accent.light)),
                    if focused() { 255 } else { 0 },
                )
            })
            .px(px(18.0))
            .py(px(8.0))
            .rounded(px(style.radius(RADIUS)))
            .child(paint(
                move || DisplayRow {
                    role: "multiview-warning-choice".into(),
                    title: label.into(),
                    focused: focused(),
                    font_size: OSD_TEXT,
                    ..Default::default()
                },
                move || text(label).text_size(px(OSD_TEXT)).text_color(rgb(WHITE)),
            ))
            .bg(move || {
                if focused() {
                    tint(accent(), FOCUS_ALPHA)
                } else {
                    tint(WHITE, RESTING_ALPHA)
                }
            })
            .on_press(move || (store.hooks().choose)(i))
    };
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(tint(0x000000, 0x80))
        .pointer_events(PointerEvents::Auto)
        // A tap beside the dialog closes it.
        .on_press(move || (store.hooks().tap)(usize::MAX))
        .child(
            view()
                .w(px(380.0))
                .gap(px(10.0))
                .px(px(24.0))
                .py(px(20.0))
                .rounded(px(style.radius(RADIUS_LARGE)))
                .bg(panel)
                .pointer_events(PointerEvents::Auto)
                .on_press(|| {})
                .child(
                    view()
                        .role(AccessibilityRole::Header)
                        .label(move || content.with(|c| c.0.clone()))
                        .child(paint(
                            move || DisplayRow {
                                role: "multiview-warning-title".into(),
                                title: content.with(|c| c.0.clone()),
                                font_size: OSD_TITLE,
                                ..Default::default()
                            },
                            move || {
                                text(move || content.with(|c| c.0.clone()))
                                    .text_size(px(OSD_TITLE))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(WHITE))
                            },
                        )),
                )
                .child(
                    view()
                        .role(AccessibilityRole::Text)
                        .label(move || content.with(|c| c.1.clone()))
                        .child(paint(
                            move || DisplayRow {
                                role: "multiview-warning-detail".into(),
                                title: content.with(|c| c.1.clone()),
                                font_size: OSD_DETAIL,
                                ..Default::default()
                            },
                            move || {
                                text(move || content.with(|c| c.1.clone()))
                                    .text_size(px(OSD_DETAIL))
                                    .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
                            },
                        )),
                )
                .child(
                    view()
                        .mt(px(6.0))
                        .gap(px(8.0))
                        .flex_row()
                        .children((0..WARNING_CHOICES.len()).map(choice)),
                ),
        )
}
