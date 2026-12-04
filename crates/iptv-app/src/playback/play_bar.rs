//! The pointer's play bar at the bottom of full-screen video: on the
//! desktop the mouse moving over the video shows it, on a tablet a tap
//! (a click on the desktop) shows it and another hides it; it hides after
//! a few seconds without input, but not while the mouse rests on it nor
//! while a screen reader runs (`iptv_presentation::play_bar`). A TV opens the
//! same bar with OK or Menu and traverses its controls with the D-pad.
//!
//! Above the controls: a single compact line with the channel, program title,
//! stream quality and (on wider screens) what is on next. The controls sit
//! by function, the same on every device
//! (`iptv_presentation::play_bar::layout`): sound and picture at the
//! leading edge with Channels and Guide after them, the transport centered,
//! and Favorite, details and Record before the ways to watch at the
//! trailing edge: three clusters, the room to spare on either side of the
//! transport. Every
//! offered control shows when the row has room; otherwise More holds those
//! the device's input ranks lowest (Record now first on Android handhelds).
//! Live playback omits the timeline row; catch-up and on-demand playback show
//! the interactive timeline below the controls.
//! The bar acts on the full-screen player (surface 0). While multiview's grid is open it
//! does not show (the tiles take the taps), and its state then times the
//! grid's pointer chrome instead (`multiview.rs`). On a multiview detour
//! (a tile watched full screen) its Multiview button goes back to the
//! grid.

use crate::kit::i18n::tr;

mod info;
mod progress;

use std::time::Duration;

use iptv_core::tracks::Kind as Track;
use iptv_nav::{Action, RemoteKey};
use iptv_presentation::capabilities::RecordNow;
use iptv_presentation::channel_list::ListMode;
use iptv_presentation::menu::Origin;
use iptv_presentation::panels::QuickAction;
use iptv_presentation::play_bar::layout::{self as order, Arrangement as Layout, Input, Measures};
use iptv_presentation::play_bar::{Control, PlayBar};
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;
use nsh_core::{Checked, TouchEvent};

use crate::kit::ui_kit::icons::{self, Icon};
use crate::theme::{RADIUS_LARGE, RESTING_ALPHA, TEXT_DISABLED_ALPHA};
use crate::{Playback, Ui, ViewMode, tint};

const WHITE: u32 = 0xFFFFFF;
const PANEL_ALPHA: u8 = 0xE0;
/// Volume and window full screen are the app's on the desktop only
/// (Linux and macOS; Android keeps the system volume).
const DESKTOP: bool = crate::host::DESKTOP;

/// Whether the device has a pointer for the bar: anything but a TV (its
/// remote has the panels) and a terminal.
pub fn available() -> bool {
    idiom() != Idiom::Terminal
}
/// Pointer gestures retain their existing TV info-card behavior.
pub fn pointer_available() -> bool {
    !matches!(idiom(), Idiom::Tv | Idiom::Terminal)
}

/// A button's side: a finger's target on touch devices, slimmer under a
/// desktop mouse. The phone uses Apple's 44-point touch minimum.
fn target() -> f32 {
    if idiom() == Idiom::Desktop {
        34.0
    } else if crate::kit::scale::phone() {
        44.0
    } else {
        48.0
    }
}

/// Whether the bar shows the full interactive timeline row: catch-up and
/// on-demand playback (including while a title is still preparing). Live TV
/// uses a slim hairline progress bar at the top of the panel instead.
fn show_timeline(ui: crate::PlaybackUi) -> bool {
    matches!(ui.playback.get(), Playback::CatchUp { .. }) || crate::playback::on_demand::active(ui)
}

/// Whether the bar has the desktop's own controls (the volume slider, the
/// window's full screen): a desktop build, not a TV, and not a headless
/// phone (whose device has neither).
fn desktop_controls() -> bool {
    DESKTOP && idiom() != Idiom::Tv && !crate::kit::scale::phone()
}

/// Keep enough room for the centered transport in tight windows.
fn bar_margin() -> f32 {
    let safe = safe_area();
    safe.left.0.max(safe.right.0)
        + if crate::kit::scale::phone() || crate::kit::viewport::size().width.0 < 360.0 {
            PHONE_BAR_MARGIN
        } else {
            BAR_MARGIN
        }
}

/// Whether the bar is on screen.
pub fn shows(ui: Ui) -> bool {
    ui.chrome.mode.get() == ViewMode::Fullscreen
        && (idiom() == Idiom::Tv || !ui.keys_shown())
        && ui.playback.play_bar.with(|b| b.shown)
        && !crate::playback::multiview::is_open(ui.playback)
        && available()
        // A chooser needs usable list rows on a short landscape screen.
        // The held bar returns with its original focus when the popup closes.
        && (crate::kit::viewport::size().height.0 - safe_area().top.0 - safe_area().bottom.0 >= 400.0
            || !(ui.screens.chooser.with(Option::is_some) || ui.screens.description.with(Option::is_some)))
}

/// Leaving full screen or a key (off a TV) hides the bar; it stays while
/// a popup over the video (a chooser, the program details) is open or a
/// screen reader runs.
pub fn bind(ui: Ui) {
    effect(move || {
        let away = ui.chrome.mode.get() != ViewMode::Fullscreen
            || (idiom() != Idiom::Tv && ui.keys_shown());
        if away && ui.playback.play_bar.with_untracked(|b| b.shown) {
            ui.playback.play_bar.update(PlayBar::hide);
        }
    });
    // A screen reader's user moves from control to control by swipes, a
    // switch user by switch, slower than the delay: the bar stays until
    // it is hidden.
    effect(move || {
        let reader = crate::wiring::device::assistive();
        if untracked(|| ui.playback.play_bar.with(|b| b.reader != reader)) {
            untracked(|| update(ui, |b, now| b.screen_reader(reader, now)));
        }
    });
    // Otherwise it waits at least as long as the system recommends for
    // controls (Android's accessibility timeout).
    effect(move || {
        let idle = iptv_presentation::play_bar::HIDE_AFTER_MS
            .max(crate::wiring::device::recommended().controls_ms);
        if untracked(|| ui.playback.play_bar.with(|b| b.idle_ms() != idle)) {
            untracked(|| update(ui, |b, now| b.set_idle_ms(idle, now)));
        }
    });
    let popup = computed(move || {
        ui.screens.chooser.with(Option::is_some)
            || ui.screens.description.with(Option::is_some)
            || ui.cast.picker_open.get()
    });
    effect(move || {
        let open = popup.get();
        if untracked(|| ui.playback.play_bar.with(|b| b.held != open)) {
            untracked(|| update(ui, |b, now| b.hold(open, now)));
        }
    });
}

/// The bar's height above the window's bottom (with its margin and the
/// safe area): popups over the video keep clear of it. Until the first
/// layout use an estimate.
pub fn height(playback: crate::PlaybackUi) -> f32 {
    if let Some(size) = playback.play_bar_size.get() {
        return size.height.0;
    }
    let row = target();
    let extra = if show_timeline(playback) {
        PANEL_GAP + progress::TIMELINE_HEIGHT
    } else {
        0.0
    };
    PANEL_PAD_Y
        + info::ESTIMATED_HEIGHT
        + PANEL_GAP
        + row
        + extra
        + PANEL_PAD_Y
        + BAR_BOTTOM_MARGIN
        + safe_area().bottom.0
}

/// Changes the bar's state and (re)schedules its hiding.
fn update(ui: Ui, f: impl FnOnce(&mut PlayBar, u64)) {
    // An auxiliary control (Guide, for example) can close its window and
    // dispose this local presentation before the press handler finishes.
    if untracked(|| ui.playback.play_bar.try_get()).is_none() {
        return;
    }
    let now = ui.now_ms();
    ui.playback.play_bar.update(|b| f(b, now));
    let Some(at) = ui.playback.play_bar.with_untracked(PlayBar::hide_at_ms) else {
        return;
    };
    // The window owns the idle deadline even when a resize replaces a button.
    ui.owner.run(|| {
        let _task = set_timeout(Duration::from_millis(at.saturating_sub(now)), move || {
            let now = ui.now_ms();
            // Later input moved the deadline: then this does nothing.
            if untracked(|| ui.playback.play_bar.try_get())
                .is_some_and(|b| b.hide_at_ms().is_some_and(|at| now >= at))
            {
                ui.playback.play_bar.update(|b| {
                    b.tick(now);
                });
            }
        });
    });
}

/// The bar replaces the remote's panels while a pointer is used.
fn show(ui: Ui, f: impl FnOnce(&mut PlayBar, u64)) {
    if ui.playback.panels.with_untracked(|p| p.shown) != iptv_presentation::panels::Shown::Hidden {
        ui.playback.panels.update(|p| p.hide());
    }
    update(ui, f);
}

/// The mouse moved over full-screen video (a TV's air mouse leaves the
/// remote's panels as they are: no bar there).
pub fn pointer_moved(ui: Ui) {
    if !pointer_available() {
        return;
    }
    show(ui, PlayBar::pointer_moved);
}

/// A tap or a click on full-screen video.
pub fn tapped(ui: Ui) {
    show(ui, PlayBar::tapped);
}

/// A remote key held over the bar decides tap or hold at `at` (ms): the
/// bar stays until then.
pub(crate) fn keep_until(ui: Ui, at: u64) {
    update(ui, |b, _| b.keep_until(at));
}

/// That key's press was decided: the bar's own delay alone counts.
pub(crate) fn release_hold(ui: Ui) {
    update(ui, |b, _| b.release_hold());
}

/// A control of the bar (or of multiview's pointer chrome) acted.
pub(crate) fn used(ui: Ui) {
    update(ui, PlayBar::used);
}

/// The mouse came over the bar (or multiview's toolbar), or left it.
pub(crate) fn hover(ui: Ui, over: bool) {
    update(ui, |b, now| b.hover(over, now));
}

pub fn layer(ui: Ui, back_action: fn(Ui) -> bool) -> impl IntoElement {
    // Back belongs to the pointer chrome: keys and auto-hide hide both.
    let shown = computed(move || shows(ui));
    when(
        move || shown.get(),
        move || {
            view()
                .absolute()
                .inset_0()
                .test_id("play-bar-layer")
                .accessibility_elements_hidden(move || {
                    ui.overlay_open(|overlay| {
                        !matches!(
                            overlay,
                            crate::kit::overlay::Overlay::Chooser
                                | crate::kit::overlay::Overlay::Description
                        )
                    })
                })
                .pointer_events(PointerEvents::BoxNone)
                .child(when(
                    move || ui.back_controls(),
                    move || back(ui, back_action),
                ))
                .child(bar(ui))
        },
    )
}

/// A tablet's way back from full-screen video, where an iPad's players
/// keep it: a round ‹ top left, with the bar. It leaves at once for the
/// guide, a played title's details (Movies or Shows), Recordings, or
/// multiview's grid from a tile watched full screen (its
/// accessibility label says which; a remote's Back and an iPad's swipe
/// from the left edge hide the bar first).
fn back(ui: Ui, back_action: fn(Ui) -> bool) -> impl IntoElement {
    let side = target();
    view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .pl_safe_area_plus(px(20.0))
        .pt_safe_area_plus(px(16.0))
        // Only the button takes presses: around it they reach the video.
        .pointer_events(PointerEvents::BoxNone)
        .child(
            crate::kit::ui_kit::round_back(
                side,
                0.0,
                back_bg(ui),
                move || {
                    if crate::playback::multiview::detour(ui.playback) {
                        tr("Multiview")
                    } else if ui.playback.player.recorded.with(Option::is_some) {
                        tr("Recordings")
                    } else if let Some(kind) = crate::screens::vod_view::returns_to(ui) {
                        if kind == iptv_core::vod::Kind::Movie {
                            tr("Movies")
                        } else {
                            tr("Shows")
                        }
                    } else {
                        tr("Guide")
                    }
                },
                move || {
                    ui.touched();
                    log::info!("iptv play bar: back");
                    ui.playback.panels.update(|p| p.hide());
                    ui.playback.play_bar.update(PlayBar::hide);
                    back_action(ui);
                },
            )
            .test_id("play-bar-back"),
        )
}

/// The round ‹'s color over video (the player's, the guide's over its
/// preview): the bar's panel.
pub(crate) fn back_bg(ui: Ui) -> impl Fn() -> Rgba + Copy + 'static {
    move || tint(ui.app.theme.with(|t| t.background.panel), PANEL_ALPHA)
}

/// The bar's margin at the window's sides and bottom, and the panel's padding
/// and vertical gap inside it (points).
const BAR_MARGIN: f32 = 24.0;
const PHONE_BAR_MARGIN: f32 = 12.0;
const BAR_BOTTOM_MARGIN: f32 = 10.0;
const PANEL_PADDING: f32 = 10.0;
const PANEL_PAD_Y: f32 = 6.0;
const PANEL_GAP: f32 = 3.0;
/// The least gap between the bar's groups.
const GROUP_GAP: f32 = 6.0;
/// The gap between a group's buttons.
const BUTTON_GAP: f32 = 2.0;
const VOLUME_WIDTH: f32 = 96.0;

fn group_gap() -> f32 {
    if crate::kit::viewport::size().width.0 < 360.0 {
        4.0
    } else {
        GROUP_GAP
    }
}

fn measures() -> Measures {
    Measures {
        button: target(),
        volume: VOLUME_WIDTH,
        button_gap: BUTTON_GAP,
        group_gap: group_gap(),
    }
}

/// How the viewer works the bar, which decides what it keeps longest.
fn input() -> Input {
    match idiom() {
        Idiom::Tv => Input::Dpad,
        Idiom::Desktop => Input::Pointer,
        _ => Input::Touch,
    }
}

fn layout(ui: Ui) -> Layout {
    let width = ui
        .playback
        .play_bar_size
        .get()
        .map_or_else(|| crate::kit::viewport::size().width.0, |s| s.width.0);
    layout_for_width(ui, width)
}

pub(crate) fn overflow(ui: Ui, width: f32) -> Vec<Control> {
    layout_for_width(ui, width).more
}

/// The controls offered now, arranged by function in the bar's width
/// (`iptv_presentation::play_bar::layout`): all of them when they fit.
fn layout_for_width(ui: Ui, width: f32) -> Layout {
    use Control::*;
    let available = width - 2.0 * (bar_margin() + PANEL_PADDING);
    let offered: Vec<_> = order::GROUPS
        .iter()
        .flat_map(|group| group.iter().copied())
        .filter(|c| match c {
            Pip => crate::playback::pip::supported(ui.playback) && enabled(ui, Pip),
            Record => enabled(ui, Record),
            More => false,
            _ => shown(ui, *c),
        })
        .collect();
    // Record now goes first where it is secondary
    // (`capabilities::record_now`); Cast stays while it runs a session.
    let priority = order::ranking(
        input(),
        crate::wiring::capabilities::record_now() == RecordNow::Secondary,
        ui.cast.remote.get(),
    );
    order::arrange(&offered, &priority, measures(), available)
}

/// The bar, made again when the screen turns from a phone's into a
/// tablet's or back (a foldable phone, unfolded): its buttons' side and
/// margins are read as it is made.
fn bar(ui: Ui) -> impl IntoElement {
    when(crate::kit::scale::phone, move || bar_now(ui)).otherwise(move || bar_now(ui))
}

fn bar_now(ui: Ui) -> impl IntoElement {
    // Hidden, the bar is unmounted: forget its height, which a resize or a
    // text change meanwhile makes stale, until it lays out again.
    cleanup(move || {
        if untracked(|| ui.playback.play_bar_size.try_get()).is_some() {
            ui.playback.play_bar_size.set(None);
        }
    });
    let controls = computed(move || layout(ui));
    effect(move || {
        let focus = ui.playback.play_bar.with(|b| b.focus);
        let invalid = focus.is_some_and(|c| {
            if c == Control::Timeline {
                !show_timeline(ui.playback) || !enabled(ui, Control::Timeline)
            } else {
                !controls.with(|l| l.row.contains(&c))
            }
        });
        if invalid {
            let next = controls.with(|l| {
                if l.row.contains(&Control::PlayPause) {
                    Control::PlayPause
                } else if l.row.contains(&Control::More) {
                    Control::More
                } else {
                    Control::PlayPause
                }
            });
            update(ui, |b, now| b.focus_control(next, now));
        }
    });
    let panel = move || tint(ui.app.theme.with(|t| t.background.panel), PANEL_ALPHA);
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .px(move || px(bar_margin()))
        .pb_safe_area_plus(px(BAR_BOTTOM_MARGIN))
        .on_layout(move |b: &Bounds<Points>| {
            if ui.playback.play_bar_size.get_untracked() != Some(b.size) {
                ui.playback.play_bar_size.set(Some(b.size));
            }
        })
        // Only the panel takes presses: around it they reach the video.
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .test_id("play-bar-panel")
                .px(px(PANEL_PADDING))
                .pt(px(PANEL_PAD_Y))
                .pb(px(PANEL_PAD_Y))
                .gap(px(PANEL_GAP))
                .rounded(px(RADIUS_LARGE))
                .bg(panel)
                .on_mouse_enter(move |_: &MouseEvent| hover(ui, true))
                .on_mouse_leave(move |_: &MouseEvent| hover(ui, false))
                .child(info::header(ui))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(move || px(group_gap()))
                        .child(side(
                            controls,
                            Edge::Leading,
                            (order::ADJUST, group(ui, controls, order::ADJUST)),
                            (order::BROWSE, group(ui, controls, order::BROWSE)),
                        ))
                        .child(group(ui, controls, order::TRANSPORT))
                        .child(side(
                            controls,
                            Edge::Trailing,
                            (order::PROGRAM, group(ui, controls, order::PROGRAM)),
                            (order::VIEW, group(ui, controls, order::VIEW)),
                        )),
                )
                .child(when(
                    move || show_timeline(ui.playback),
                    move || progress::line(ui),
                )),
        )
}

/// An icon button shared by touch, pointer and D-pad. Admission and actions
/// are resolved from the same stable identity on every input path.
fn button(ui: Ui, control: Control, size: f32) -> View {
    // Apple's own button lies over Patina's AirPlay icon and takes its
    // clicks and its screen reader focus (`screens::airplay::overlay`).
    let apple_picker = control == Control::AirPlay
        && crate::wiring::runtime_owner::runtime()
            .native_cast_view()
            .is_some();
    let target_window = matches!(control, Control::More | Control::Fullscreen)
        .then(nsh_core::element::desktop::current_window);
    let icon_window = target_window.clone();
    let button = view()
        // Over Apple's button this is no element at all, or VoiceOver
        // would stop on a second AirPlay button.
        .role(if apple_picker {
            AccessibilityRole::None
        } else {
            AccessibilityRole::Button
        })
        .accessible(!apple_picker)
        .test_id(control_id(control))
        .disabled(move || !shown(ui, control))
        .accessibility_state(move || AccessibilityState {
            busy: match control {
                Control::Cast | Control::AirPlay => ui.cast.busy.get(),
                // A press waiting for the handoff or the receiver.
                Control::PlayPause => ui.cast.paused_intent.get().is_some(),
                _ => false,
            },
            selected: focused(ui, control),
            has_popup: control == Control::More,
            expanded: (control == Control::More).then(|| {
                ui.screens.chooser.with(|c| {
                    c.as_ref()
                        .is_some_and(|c| c.kind == crate::wiring::navigation::ChooserKind::More)
                })
            }),
            pressed: match control {
                Control::PlayPause => {
                    Some(if crate::screens::casting::paused(ui.cast, ui.playback) {
                        Checked::False
                    } else {
                        Checked::True
                    })
                }
                Control::Record => Some(if crate::screens::recordings_view::recording_active(ui) {
                    Checked::True
                } else {
                    Checked::False
                }),
                _ => None,
            },
            ..Default::default()
        })
        .flex_shrink_0()
        .w(px(size))
        .h(px(size))
        .rounded(px(size / 2.0))
        .border(px(2.0))
        .border_color(move || {
            tint(
                ui.app.theme.with(|t| t.accent.light),
                if focused(ui, control) || destination_open(ui.screens, ui.cast, control) {
                    255
                } else {
                    0
                },
            )
        })
        .items_center()
        .justify_center()
        .label(move || label(ui, control))
        // Why a control drawn disabled cannot act, said on focus (#279).
        .optional_accessibility_description(move || {
            (control == Control::Multiview)
                .then(|| crate::playback::multiview::disabled_reason(ui))
                .flatten()
                .map(SharedString::from)
        })
        .hover(|s| s.bg(tint(WHITE, RESTING_ALPHA * 3)))
        .on_press(move || {
            // Keep pending_zap intact across rapid channel-button taps (and
            // opening More when the pair overflows there).
            if matches!(
                control,
                Control::PreviousChannel | Control::NextChannel | Control::More
            ) {
                crate::playback::touch_zap::touched(ui);
            } else {
                ui.touched();
            }
            activate(ui, control, target_window.clone());
        })
        .child(
            svg(move || icons::src(icon(ui, control, icon_window.as_ref())))
                .size(px(size * 0.55))
                .text_color(move || {
                    tint(
                        if control == Control::Record
                            && crate::screens::recordings_view::recording_active(ui)
                        {
                            crate::theme::RECORDING
                        } else if destination_active(ui.cast, control) {
                            ui.app.theme.with(|t| t.accent.light)
                        } else {
                            WHITE
                        },
                        if enabled(ui, control) {
                            0xFF
                        } else {
                            TEXT_DISABLED_ALPHA
                        },
                    )
                }),
        );
    if control == Control::PlayPause {
        button.bg(tint(WHITE, RESTING_ALPHA * 2))
    } else if apple_picker {
        button.child(crate::screens::airplay::overlay(ui.cast, size))
    } else {
        button
    }
}

/// Beside each other (macOS), Cast's chooser or Apple's AirPlay menu open
/// from its button keeps that button's focused look meanwhile.
fn destination_open(
    screens: crate::ScreensUi,
    cast: crate::screens::casting::CastUi,
    control: Control,
) -> bool {
    match control {
        Control::Cast if crate::screens::airplay::beside_cast() => screens.chooser.with(|c| {
            c.as_ref()
                .is_some_and(|c| c.kind == crate::wiring::navigation::ChooserKind::Cast)
        }),
        Control::AirPlay => cast.picker_open.get(),
        _ => false,
    }
}

/// Its destination plays the channel: the icon takes the accent color.
fn destination_active(cast: crate::screens::casting::CastUi, control: Control) -> bool {
    match control {
        Control::AirPlay => crate::screens::airplay::in_use(cast),
        // Beside AirPlay, Cast is active for its network receivers only.
        Control::Cast if crate::screens::airplay::beside_cast() => {
            cast.remote.get() && !crate::screens::airplay::in_use(cast)
        }
        _ => false,
    }
}

fn control_label(control: Control) -> &'static str {
    match control {
        Control::Mute => crate::kit::i18n::key("Mute"),
        Control::Listen => crate::kit::i18n::key("Listen to this"),
        Control::More => crate::kit::i18n::key("More options"),
        Control::Volume => crate::kit::i18n::key("Volume"),
        Control::PreviousChannel => crate::kit::i18n::key("Previous channel"),
        Control::Rewind => crate::kit::i18n::key("Rewind"),
        Control::PlayPause => crate::kit::i18n::key("Play or pause"),
        Control::Forward => crate::kit::i18n::key("Fast-forward"),
        Control::NextChannel => crate::kit::i18n::key("Next channel"),
        Control::Record => crate::kit::i18n::key("Record"),
        Control::Favorite => crate::kit::i18n::key("Favorite"),
        Control::Tracks => crate::kit::i18n::key("Subtitles and tracks"),
        Control::Details => crate::kit::i18n::key("Program details"),
        Control::Picture => crate::kit::i18n::key("Display"),
        Control::Channels => crate::kit::i18n::key("Channel list"),
        Control::Multiview => crate::kit::i18n::key("Multiview"),
        Control::Cast => crate::kit::i18n::key("Cast to TV"),
        Control::AirPlay => crate::kit::i18n::key("AirPlay"),
        Control::Pip => crate::kit::i18n::key("Picture in picture"),
        Control::NewWindow => crate::kit::i18n::key("New window"),
        Control::Guide => crate::kit::i18n::key("TV guide"),
        Control::Search => crate::kit::i18n::key("Search"),
        Control::Fullscreen => crate::kit::i18n::key("Full screen"),
        Control::Timeline => crate::kit::i18n::key("Playback position"),
    }
}
fn control_id(control: Control) -> &'static str {
    match control {
        Control::Mute => "play-bar-mute",
        Control::Listen => "play-bar-listen",
        Control::Volume => "play-bar-volume",
        Control::More => "play-bar-more",
        Control::PreviousChannel => "play-bar-previous-channel",
        Control::Rewind => "play-bar-rewind",
        Control::PlayPause => "play-bar-play-pause",
        Control::Forward => "play-bar-forward",
        Control::NextChannel => "play-bar-next-channel",
        Control::Record => "play-bar-record",
        Control::Favorite => "play-bar-favorite",
        Control::Tracks => "play-bar-tracks",
        Control::Details => "play-bar-details",
        Control::Picture => "play-bar-picture",
        Control::Channels => "play-bar-channels",
        Control::Multiview => "play-bar-multiview",
        Control::Cast => "play-bar-cast",
        Control::AirPlay => "play-bar-airplay",
        Control::Pip => "play-bar-pip",
        Control::NewWindow => "play-bar-new-window",
        Control::Guide => "play-bar-guide",
        Control::Search => "play-bar-search",
        Control::Fullscreen => "play-bar-fullscreen",
        Control::Timeline => "play-bar-seek",
    }
}

/// A control drawn disabled that still takes the focus and a press, to
/// say why it cannot act: multiview on a TV at the account's limit
/// (#279). Every other control the bar cannot use is left out.
fn explains(ui: Ui, control: Control) -> bool {
    control == Control::Multiview
        && !enabled(ui, control)
        && matches!(
            crate::playback::multiview::offer(ui),
            iptv_presentation::capabilities::MultiviewOffer::Disabled(_)
        )
}

/// Whether the bar shows `control` (enabled, or explaining why not).
fn shown(ui: Ui, control: Control) -> bool {
    enabled(ui, control) || explains(ui, control)
}

fn enabled(ui: Ui, control: Control) -> bool {
    use iptv_core::cast::Command;
    match control {
        Control::PreviousChannel | Control::NextChannel => {
            pointer_available() && crate::playback::touch_zap::live(ui)
        }
        Control::Rewind | Control::Forward | Control::Timeline => {
            matches!(ui.playback.playback.get(), Playback::CatchUp { .. })
                || crate::playback::on_demand::seekable(ui.playback)
        }
        Control::Record => {
            crate::playback::player_panels::enabled(ui, iptv_presentation::panels::Control::Record)
        }
        Control::Favorite | Control::Details => ui.playback.playing.get().is_some(),
        // Kept whenever this device plays a stream, so the bar does not
        // shift and the chooser can say there are no subtitles (#486).
        Control::Tracks => {
            !ui.cast.remote.get() && ui.playback.player.main().source.with(Option::is_some)
        }
        Control::Multiview => {
            !ui.cast.remote.get() && crate::playback::multiview::availability(ui).available()
        }
        // Network receivers only: AirPlay through Apple's menu has its own control.
        Control::Cast => {
            crate::screens::casting::available(ui)
                && crate::wiring::runtime_owner::runtime().network_cast_available()
        }
        Control::AirPlay => crate::screens::airplay::offered(ui),
        Control::Pip => !ui.cast.remote.get() && crate::playback::pip::can_enter(ui),
        // A desktop's own screen only: never a TV, tablet or phone layout.
        Control::NewWindow => {
            DESKTOP
                && idiom() == Idiom::Desktop
                && crate::playback::player_windows::can_open_window(ui.playback)
        }
        Control::PlayPause => crate::screens::casting::supports(
            ui,
            if crate::screens::casting::paused(ui.cast, ui.playback) {
                Command::Play
            } else {
                Command::Pause
            },
        ),
        Control::Mute => crate::screens::casting::supports(ui, Command::ToggleMute),
        Control::Volume => {
            desktop_controls() && crate::screens::casting::supports(ui, Command::Volume(0))
        }
        Control::Fullscreen => desktop_controls(),
        Control::Listen => {
            crate::wiring::listen::choice(ui.playback) && !crate::wiring::listen::heard(ui)
        }
        _ => true,
    }
}
pub(crate) fn activate(
    ui: Ui,
    control: Control,
    target_window: Option<nsh_core::element::desktop::WindowRef>,
) {
    used(ui);
    if !enabled(ui, control) {
        if explains(ui, control)
            && let Some(reason) =
                untracked(|| crate::playback::multiview::availability(ui)).reason()
        {
            crate::kit::toast::notify(crate::wiring::capabilities::reason(reason));
        }
        return;
    }
    log::info!("iptv play bar: {}", control_label(control));
    use crate::wiring::navigation::{
        ChooserKind as Kind, close_chooser, open_chooser, open_more_chooser,
    };
    // Keep the current reading or selection position when the user adjusts
    // playback beneath a popup. Opening another surface replaces that popup.
    if matches!(
        control,
        Control::More
            | Control::Tracks
            | Control::Details
            | Control::Picture
            | Control::Channels
            | Control::Pip
            | Control::Multiview
            | Control::Guide
            | Control::Search
            | Control::Volume
    ) {
        if ui.screens.description.with_untracked(Option::is_some) {
            crate::wiring::navigation::close_menu(ui);
            if control == Control::Details {
                return;
            }
        }
        if let Some(kind) = ui
            .screens
            .chooser
            .with_untracked(|c| c.as_ref().map(|c| c.kind))
        {
            close_chooser(ui);
            if matches!(
                (control, kind),
                (Control::More, Kind::More)
                    | (Control::Picture, Kind::Picture)
                    | (Control::Tracks, Kind::Track(_))
            ) {
                return;
            }
        }
    }
    match control {
        Control::Mute => crate::playback::media::toggle_mute(ui),
        Control::More => open_more_chooser(
            ui.screens,
            layout(ui)
                .more
                .into_iter()
                .filter(|c| shown(ui, *c))
                .collect(),
            target_window,
        ),
        Control::Listen => crate::wiring::listen::listen(ui),
        Control::Volume => open_chooser(ui, Kind::Volume),
        Control::PreviousChannel => {
            crate::playback::touch_zap::zap(ui, iptv_presentation::touch_zap::Direction::Previous)
        }
        Control::NextChannel => {
            crate::playback::touch_zap::zap(ui, iptv_presentation::touch_zap::Direction::Next)
        }
        Control::Rewind | Control::Forward => {
            let steps = crate::playback::seek::steps();
            crate::playback::seek::step(
                ui,
                if control == Control::Forward {
                    steps.forward
                } else {
                    -steps.rewind
                },
            );
        }
        Control::PlayPause => crate::playback::player::toggle_pause(ui),
        Control::Record => crate::screens::recordings_view::toggle_current(ui),
        Control::Favorite => {
            if let Some(ch) = ui.playback.playing.get_untracked() {
                crate::guide::favorites::toggle(ui, ch);
            }
        }
        // Subtitles first; it links to the audio and video choices.
        Control::Tracks => open_chooser(ui, Kind::Track(Track::Text)),
        Control::Details => details(ui),
        Control::Picture => open_chooser(ui, Kind::Picture),
        Control::Channels => {
            crate::screens::channels_view::open(ui, ListMode::Overlay);
            ui.playback.play_bar.update(PlayBar::hide);
        }
        Control::Multiview => {
            ui.playback.play_bar.update(PlayBar::hide);
            crate::playback::multiview::open(ui);
        }
        Control::Cast => crate::screens::casting::open(ui),
        // Apple's menu opens only from a click on its own button, which
        // lies over this one and takes that click; a port without Apple's
        // view chooses AirPlay directly.
        Control::AirPlay => {
            if crate::wiring::runtime_owner::runtime()
                .native_cast_view()
                .is_none()
            {
                crate::screens::casting::select_airplay(ui);
            } else {
                // A key or the remote: Apple's button opens its menu.
                ui.cast.airplay_menu.update(|n| *n += 1);
            }
        }
        Control::Pip => {
            ui.playback.play_bar.update(PlayBar::hide);
            crate::playback::pip::enter(ui);
        }
        Control::NewWindow => crate::playback::player_windows::open_window(ui.playback, ui.guide),
        Control::Guide => crate::playback::player_keys::press_quick(ui, QuickAction::Guide),
        Control::Search => crate::screens::search_view::open(ui),
        Control::Fullscreen => {
            let Some(window) = target_window else {
                return;
            };
            let full = window
                .state()
                .is_some_and(|s| s.mode == nsh_core::desktop::WindowMode::FullScreen);
            window.set_mode(if full {
                nsh_core::desktop::WindowMode::Normal
            } else {
                nsh_core::desktop::WindowMode::FullScreen
            });
        }
        Control::Timeline => {
            if crate::playback::seek::pending(ui.playback) {
                crate::playback::seek::commit_now(ui);
            }
            ui.playback
                .play_bar
                .update(|b| b.focus_control(Control::PlayPause, ui.now_ms()));
        }
    }
    used(ui);
}

pub(crate) fn focused(ui: Ui, control: Control) -> bool {
    idiom() == Idiom::Tv
        && ui.keys_shown()
        && ui.playback.play_bar.with(|b| b.focus == Some(control))
}
/// Open the shared bar with Play/pause focused.
pub fn remote(ui: Ui) {
    show(ui, PlayBar::remote);
}
pub fn captures(ui: Ui) -> bool {
    idiom() == Idiom::Tv && shows(ui)
}
/// Returns true for D-pad actions owned by the visible shared bar.
pub fn key(ui: Ui, key: RemoteKey, action: Action, repeat: bool) -> bool {
    if !captures(ui) {
        return false;
    }
    // Context::Controls already maps arrows to moves. Use the physical arrows
    // too so player-specific zap/seek preferences cannot steal bar navigation.
    let direction = match key {
        RemoteKey::Left => Some(Action::MoveLeft),
        RemoteKey::Right => Some(Action::MoveRight),
        RemoteKey::Up => Some(Action::MoveUp),
        RemoteKey::Down => Some(Action::MoveDown),
        _ => None,
    };
    let action = direction.unwrap_or(action);
    if repeat
        && matches!(
            action,
            Action::Select | Action::ShowPanels | Action::ShowControls
        )
    {
        used(ui);
        return true;
    }
    match action {
        Action::MoveLeft | Action::MoveRight => {
            let forward = action == Action::MoveRight;
            if focused(ui, Control::Timeline) && enabled(ui, Control::Timeline) {
                seek_timeline(ui, forward);
            } else {
                let enabled = layout(ui)
                    .row
                    .into_iter()
                    .filter(|c| shown(ui, *c))
                    .collect::<Vec<_>>();
                update(ui, |b, now| {
                    b.move_focus(if forward { 1 } else { -1 }, &enabled, now)
                });
            }
        }
        Action::MoveDown => {
            if enabled(ui, Control::Timeline) {
                update(ui, |b, now| b.focus_control(Control::Timeline, now));
            } else {
                used(ui);
            }
        }
        Action::MoveUp => {
            update(ui, |b, now| b.focus_control(Control::PlayPause, now));
        }
        Action::Select | Action::ShowPanels => {
            if let Some(control) = ui.playback.play_bar.with_untracked(|b| b.focus) {
                activate(ui, control, None);
            }
        }
        Action::ShowControls if key == RemoteKey::Menu => {
            ui.playback.play_bar.update(PlayBar::hide)
        }
        Action::ShowControls => remote(ui),
        _ => return false,
    }
    true
}

/// D-pad and native adjustable actions use the same seek admission and step.
pub(crate) fn seek_timeline(ui: Ui, forward: bool) {
    if enabled(ui, Control::Timeline) {
        let step = crate::playback::seek::steps().timebar;
        crate::playback::seek::step(ui, if forward { step } else { -step });
        used(ui);
    }
}

/// The bar's edge a side of the transport packs its groups against.
#[derive(Clone, Copy)]
enum Edge {
    Leading,
    Trailing,
}

/// One side of the transport: its `leading` group, a group gap, then its
/// `trailing` group, packed against `edge` with the room to spare between
/// them and the transport (`iptv_presentation::play_bar::layout`).
fn side(
    controls: Memo<Layout>,
    edge: Edge,
    (leading, leading_view): (&'static [Control], View),
    (trailing, trailing_view): (&'static [Control], View),
) -> View {
    let both = move || {
        controls.with(|l| {
            [leading, trailing]
                .iter()
                .all(|group| group.iter().any(|c| l.row.contains(c)))
        })
    };
    let side = view()
        .flex_row()
        .items_center()
        .flex_1()
        .min_w(move || px(controls.with(|l| measures().side(leading, trailing, &l.row))));
    match edge {
        Edge::Leading => side.justify_start(),
        Edge::Trailing => side.justify_end(),
    }
    .child(leading_view)
    .child(
        view()
            .flex_shrink_0()
            .min_w(move || px(if both() { group_gap() } else { 0.0 })),
    )
    .child(trailing_view)
}

/// A group's buttons, side by side.
fn group(ui: Ui, controls: Memo<Layout>, candidates: &'static [Control]) -> View {
    view()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(px(BUTTON_GAP))
        .children(candidates.iter().copied().map(move |c| {
            when(
                move || controls.with(|l| l.row.contains(&c)),
                move || {
                    if c == Control::Volume {
                        return volume(ui);
                    }
                    button(ui, c, target())
                },
            )
        }))
}

/// The center action reopens a completed on-demand title from the beginning.
fn play_again(ui: crate::PlaybackUi) -> bool {
    crate::playback::on_demand::active(ui)
        && ui.player.main().finished.get()
        && ui.player.main().native_published()
}

fn icon(ui: Ui, c: Control, window: Option<&nsh_core::element::desktop::WindowRef>) -> Icon {
    match c {
        Control::Mute
            if crate::playback::media::muted(ui.playback)
                || ui.playback.media.volume.with(|v| v.level == 0) =>
        {
            Icon::Muted
        }
        Control::Mute | Control::Volume => Icon::Volume,
        Control::Listen => Icon::Listen,
        Control::Channels => Icon::ChannelList,
        Control::Guide => Icon::Guide,
        Control::PreviousChannel => Icon::ChannelPrevious,
        Control::Rewind => Icon::Rewind,
        Control::PlayPause
            if crate::screens::casting::paused(ui.cast, ui.playback) || play_again(ui.playback) =>
        {
            Icon::Play
        }
        Control::PlayPause => Icon::Pause,
        Control::Forward => Icon::Forward,
        Control::NextChannel => Icon::ChannelNext,
        Control::Favorite
            if ui
                .playback
                .playing
                .get()
                .is_some_and(|ch| ui.app.favorites.with(|f| f.contains(&ch))) =>
        {
            Icon::StarFilled
        }
        Control::Favorite => Icon::Star,
        Control::Cast => Icon::Cast,
        Control::AirPlay => Icon::AirPlay,
        Control::Pip => Icon::PictureInPicture,
        Control::NewWindow => Icon::NewWindow,
        Control::Multiview => Icon::Multiview,
        Control::Record => Icon::Record,
        Control::More => Icon::More,
        Control::Tracks => Icon::Subtitles,
        Control::Details => Icon::Info,
        Control::Picture => Icon::PictureSize,
        Control::Fullscreen
            if window
                .and_then(|w| w.state())
                .is_some_and(|s| s.mode == nsh_core::desktop::WindowMode::FullScreen) =>
        {
            Icon::ExitFullScreen
        }
        Control::Fullscreen => Icon::FullScreen,
        _ => unreachable!("only toolbar controls have icons"),
    }
}

pub(crate) fn label(ui: Ui, c: Control) -> &'static str {
    match c {
        Control::Record if crate::screens::recordings_view::recording_active(ui) => {
            tr("Stop recording")
        }
        Control::Multiview if crate::playback::multiview::detour(ui.playback) => {
            tr("Back to multiview")
        }
        Control::PlayPause if play_again(ui.playback) => tr("Play again"),
        _ => tr(control_label(c)),
    }
}

/// The desktop's volume: press or drag along it.
fn volume(ui: Ui) -> View {
    let level = move || f32::from(crate::playback::media::audible_volume(ui.playback)) / 100.0;
    let set = move |e: &TouchEvent| {
        if let Some(p) = e.points.iter().find(|p| p.changed) {
            let at = (p.location.x.0 / VOLUME_WIDTH * 100.0).round() as i32;
            crate::playback::media::set_volume(ui, at);
            used(ui);
        }
    };
    view()
        .test_id(control_id(Control::Volume))
        .w(px(VOLUME_WIDTH))
        .h(px(24.0))
        .justify_center()
        .label(move || tr("Volume"))
        .child(
            view()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(tint(WHITE, RESTING_ALPHA * 2))
                .child(
                    view()
                        .h_full()
                        .rounded(px(2.0))
                        .w(move || percentage(level()))
                        .bg(rgb(WHITE)),
                ),
        )
        // On top, for touches' places along the whole bar.
        .child(view().absolute().inset_0().on_touch(set))
}

/// Open details for the programme currently on the bar.
fn details(ui: Ui) {
    let (channel, p) = untracked(|| progress::program(ui));
    crate::screens::recordings_view::remember(
        ui.screens,
        Origin {
            channel,
            program_start: p.start,
        },
    );
    ui.screens.description.set(Some(Origin {
        channel,
        program_start: p.start,
    }));
}
