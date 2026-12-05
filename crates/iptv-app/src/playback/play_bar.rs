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

use iptv_core::tracks::Kind as Track;
use iptv_nav::{Action, RemoteKey};
use iptv_presentation::capabilities::RecordNow;
use iptv_presentation::channel_list::ListMode;
use iptv_presentation::menu::Origin;
use iptv_presentation::panels::QuickAction;
use iptv_presentation::play_bar::Control;
use iptv_presentation::play_bar::layout::{self as order, Arrangement as Layout, Input, Measures};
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
fn show_timeline(owner: Owner) -> bool {
    matches!(
        crate::root::player::playback(owner),
        Playback::CatchUp { .. }
    ) || crate::playback::on_demand::active(owner)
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
    crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen
        && (idiom() == Idiom::Tv || !ui.keys_shown())
        && crate::root::play_bar::shown(ui.owner)
        && !crate::playback::multiview::is_open(ui.owner)
        && available()
        // A chooser needs usable list rows on a short landscape screen.
        // The held bar returns with its original focus when the popup closes.
        && (crate::kit::viewport::size().height.0 - safe_area().top.0 - safe_area().bottom.0 >= 400.0
            || !(crate::root::chooser::is_any_open(ui.owner)
                || crate::root::menu::is_description_open(ui.owner)))
}

/// Leaving full screen or a key (off a TV) hides the bar; it stays while
/// a popup over the video (a chooser, the program details) is open or a
/// screen reader runs.
pub fn bind(ui: Ui) {
    effect(move || {
        let away = crate::root::chrome::mode(ui.owner) != ViewMode::Fullscreen
            || (idiom() != Idiom::Tv && ui.keys_shown());
        if away && crate::root::play_bar::shown_untracked(ui.owner) {
            crate::root::play_bar::hide(ui.owner);
        }
    });
    // A screen reader's user moves from control to control by swipes, a
    // switch user by switch, slower than the delay: the bar stays until
    // it is hidden.
    effect(move || {
        let reader = crate::wiring::device::assistive();
        untracked(|| {
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::ScreenReader(reader),
            )
        });
    });
    // Otherwise it waits at least as long as the system recommends for
    // controls (Android's accessibility timeout).
    effect(move || {
        let idle = iptv_presentation::play_bar::HIDE_AFTER_MS
            .max(crate::wiring::device::recommended().controls_ms);
        untracked(|| {
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::SetIdleMs(idle),
            )
        });
    });
    let popup = computed(move || {
        crate::root::chooser::is_any_open(ui.owner)
            || crate::root::menu::is_description_open(ui.owner)
            || crate::root::cast::picker_open(ui.owner)
    });
    effect(move || {
        let open = popup.get();
        untracked(|| {
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::Hold(open),
            )
        });
    });
}

/// The bar's height above the window's bottom (with its margin and the
/// safe area): popups over the video keep clear of it. Until the first
/// layout use an estimate.
pub fn height(owner: Owner, _playback: crate::PlaybackUi) -> f32 {
    if let Some(size) = crate::root::play_bar::size(owner) {
        return size.height.0;
    }
    let row = target();
    let extra = if show_timeline(owner) {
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

/// The bar replaces the remote's panels while a pointer is used.
fn show(ui: Ui, cmd: crate::root::play_bar::PlayBarCommand) {
    if crate::root::panels::shown_untracked(ui.owner) != iptv_presentation::panels::Shown::Hidden {
        crate::root::panels::command(ui.owner, crate::root::panels::PanelCommand::Hide);
    }
    crate::root::play_bar::command(ui.owner, cmd);
}

/// The mouse moved over full-screen video (a TV's air mouse leaves the
/// remote's panels as they are: no bar there).
pub fn pointer_moved(ui: Ui) {
    if !pointer_available() {
        return;
    }
    show(ui, crate::root::play_bar::PlayBarCommand::PointerMoved);
}

/// A tap or a click on full-screen video.
pub fn tapped(ui: Ui) {
    show(ui, crate::root::play_bar::PlayBarCommand::Tapped);
}

/// A remote key held over the bar decides tap or hold at `at` (ms): the
/// bar stays until then.
pub(crate) fn keep_until(ui: Ui, at: u64) {
    crate::root::play_bar::command(
        ui.owner,
        crate::root::play_bar::PlayBarCommand::KeepUntil(at),
    );
}

/// That key's press was decided: the bar's own delay alone counts.
pub(crate) fn release_hold(ui: Ui) {
    crate::root::play_bar::command(ui.owner, crate::root::play_bar::PlayBarCommand::ReleaseHold);
}

/// A control of the bar (or of multiview's pointer chrome) acted.
pub(crate) fn used(ui: Ui) {
    crate::root::play_bar::command(ui.owner, crate::root::play_bar::PlayBarCommand::Used);
}

/// The mouse came over the bar (or multiview's toolbar), or left it.
pub(crate) fn hover(ui: Ui, over: bool) {
    crate::root::play_bar::command(ui.owner, crate::root::play_bar::PlayBarCommand::Hover(over));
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
                    if crate::playback::multiview::detour(ui.owner) {
                        tr("Multiview")
                    } else if crate::root::player::player(ui.owner)
                        .recorded
                        .with(Option::is_some)
                    {
                        tr("Recordings")
                    } else if let Some(kind) = crate::root::vod::returns_to(ui) {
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
                    crate::root::panels::command(ui.owner, crate::root::panels::PanelCommand::Hide);
                    crate::root::play_bar::hide(ui.owner);
                    back_action(ui);
                },
            )
            .test_id("play-bar-back"),
        )
}

/// The round ‹'s color over video (the player's, the guide's over its
/// preview): the bar's panel.
pub(crate) fn back_bg(ui: Ui) -> impl Fn() -> Rgba + Copy + 'static {
    move || tint(crate::root::shared::theme(ui.owner).background.panel, PANEL_ALPHA)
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
    let width = crate::root::play_bar::size(ui.owner)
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
            Pip => crate::playback::pip::supported(ui.owner) && enabled(ui, Pip),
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
        crate::root::cast::is_remote(ui.owner),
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
        crate::root::play_bar::clear_size_if_live(ui.owner);
    });
    let controls = computed(move || layout(ui));
    effect(move || {
        let focus = crate::root::play_bar::focus(ui.owner);
        let invalid = focus.is_some_and(|c| {
            if c == Control::Timeline {
                !show_timeline(ui.owner) || !enabled(ui, Control::Timeline)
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
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::FocusControl(next),
            );
        }
    });
    let panel = move || tint(crate::root::shared::theme(ui.owner).background.panel, PANEL_ALPHA);
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .px(move || px(bar_margin()))
        .pb_safe_area_plus(px(BAR_BOTTOM_MARGIN))
        .on_layout(move |b: &Bounds<Points>| {
            crate::root::play_bar::set_size(ui.owner, Some(b.size));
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
                    move || show_timeline(ui.owner),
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
                Control::Cast | Control::AirPlay => crate::root::cast::is_busy(ui.owner),
                // A press waiting for the handoff or the receiver.
                Control::PlayPause => crate::root::cast::paused_intent(ui.owner).is_some(),
                _ => false,
            },
            selected: focused(ui, control),
            has_popup: control == Control::More,
            expanded: (control == Control::More).then(|| {
                crate::root::chooser::open_kind(ui.owner)
                    == Some(crate::wiring::navigation::ChooserKind::More)
            }),
            pressed: match control {
                Control::PlayPause => Some(if crate::root::cast::paused(ui.owner) {
                    Checked::False
                } else {
                    Checked::True
                }),
                Control::Record => Some(if crate::root::recordings::recording_active(ui.owner) {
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
                crate::root::shared::theme(ui.owner).accent.light,
                if focused(ui, control) || destination_open(ui.screens, ui.owner, control) {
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
                            && crate::root::recordings::recording_active(ui.owner)
                        {
                            crate::theme::RECORDING
                        } else if destination_active(ui.owner, control) {
                            crate::root::shared::theme(ui.owner).accent.light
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
        button.child(crate::root::cast::airplay_overlay(ui.owner, size))
    } else {
        button
    }
}

/// Beside each other (macOS), Cast's chooser or Apple's AirPlay menu open
/// from its button keeps that button's focused look meanwhile.
fn destination_open(_screens: crate::ScreensUi, owner: Owner, control: Control) -> bool {
    match control {
        Control::Cast if crate::root::cast::airplay_beside_cast(owner) => {
            crate::root::chooser::open_kind(owner)
                == Some(crate::wiring::navigation::ChooserKind::Cast)
        }
        Control::AirPlay => crate::root::cast::picker_open(owner),
        _ => false,
    }
}

/// Its destination plays the channel: the icon takes the accent color.
fn destination_active(owner: Owner, control: Control) -> bool {
    match control {
        Control::AirPlay => crate::root::cast::airplay_in_use(owner),
        // Beside AirPlay, Cast is active for its network receivers only.
        Control::Cast if crate::root::cast::airplay_beside_cast(owner) => {
            crate::root::cast::is_remote(owner) && !crate::root::cast::airplay_in_use(owner)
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
            matches!(
                crate::root::player::playback(ui.owner),
                Playback::CatchUp { .. }
            ) || crate::playback::on_demand::seekable(ui.owner)
        }
        Control::Record => {
            crate::playback::player_panels::enabled(ui, iptv_presentation::panels::Control::Record)
        }
        Control::Favorite | Control::Details => crate::root::player::playing(ui.owner).is_some(),
        // Kept whenever this device plays a stream, so the bar does not
        // shift and the chooser can say there are no subtitles (#486).
        Control::Tracks => {
            !crate::root::cast::is_remote(ui.owner)
                && crate::root::player::player(ui.owner)
                    .main()
                    .source
                    .with(Option::is_some)
        }
        Control::Multiview => {
            !crate::root::cast::is_remote(ui.owner)
                && crate::playback::multiview::availability(ui).available()
        }
        // Network receivers only: AirPlay through Apple's menu has its own control.
        Control::Cast => {
            crate::root::cast::available(ui.owner)
                && crate::wiring::runtime_owner::runtime().network_cast_available()
        }
        Control::AirPlay => crate::root::cast::airplay_offered(ui.owner),
        Control::Pip => {
            !crate::root::cast::is_remote(ui.owner) && crate::playback::pip::can_enter(ui)
        }
        // A desktop's own screen only: never a TV, tablet or phone layout.
        Control::NewWindow => {
            DESKTOP
                && idiom() == Idiom::Desktop
                && crate::playback::player_windows::can_open_window(ui.owner, ui.playback)
        }
        Control::PlayPause => crate::root::cast::supports(
            ui.owner,
            if crate::root::cast::paused(ui.owner) {
                Command::Play
            } else {
                Command::Pause
            },
        ),
        Control::Mute => crate::root::cast::supports(ui.owner, Command::ToggleMute),
        Control::Volume => {
            desktop_controls() && crate::root::cast::supports(ui.owner, Command::Volume(0))
        }
        Control::Fullscreen => desktop_controls(),
        Control::Listen => {
            crate::wiring::listen::choice(ui.owner, ui.playback)
                && !crate::wiring::listen::heard(ui)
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
        if crate::root::menu::is_description_open_untracked(ui.owner) {
            crate::wiring::navigation::close_menu(ui.owner);
            if control == Control::Details {
                return;
            }
        }
        if let Some(kind) = crate::root::chooser::open_kind_untracked(ui.owner) {
            close_chooser(ui.owner);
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
        Control::Mute => crate::root::media::toggle_mute(ui.owner),
        Control::More => open_more_chooser(
            ui.owner,
            layout(ui)
                .more
                .into_iter()
                .filter(|c| shown(ui, *c))
                .collect(),
            target_window,
        ),
        Control::Listen => crate::wiring::listen::listen(ui),
        Control::Volume => open_chooser(ui.owner, Kind::Volume),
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
        Control::Record => crate::root::recordings::toggle_current(ui.owner),
        Control::Favorite => {
            if let Some(ch) = crate::root::player::playing_untracked(ui.owner) {
                crate::guide::favorites::toggle(ui, ch);
            }
        }
        // Subtitles first; it links to the audio and video choices.
        Control::Tracks => open_chooser(ui.owner, Kind::Track(Track::Text)),
        Control::Details => details(ui),
        Control::Picture => open_chooser(ui.owner, Kind::Picture),
        Control::Channels => {
            crate::root::channels_list::open(ui.owner, ListMode::Overlay);
            crate::root::play_bar::hide(ui.owner);
        }
        Control::Multiview => {
            crate::root::play_bar::hide(ui.owner);
            crate::playback::multiview::open(ui);
        }
        Control::Cast => crate::root::cast::open(ui.owner),
        // Apple's menu opens only from a click on its own button, which
        // lies over this one and takes that click; a port without Apple's
        // view chooses AirPlay directly.
        Control::AirPlay => {
            if crate::wiring::runtime_owner::runtime()
                .native_cast_view()
                .is_none()
            {
                crate::root::cast::select_airplay(ui.owner);
            } else {
                // A key or the remote: Apple's button opens its menu.
                crate::root::cast::bump_airplay_menu(ui.owner);
            }
        }
        Control::Pip => {
            crate::root::play_bar::hide(ui.owner);
            crate::playback::pip::enter(ui);
        }
        Control::NewWindow => crate::playback::player_windows::open_window(ui.owner, ui.playback),
        Control::Guide => crate::playback::player_keys::press_quick(ui, QuickAction::Guide),
        Control::Search => crate::root::search::open(ui.owner),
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
            if crate::playback::seek::pending(ui.owner) {
                crate::playback::seek::commit_now(ui);
            }
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::FocusControl(Control::PlayPause),
            );
        }
    }
    used(ui);
}

pub(crate) fn focused(ui: Ui, control: Control) -> bool {
    idiom() == Idiom::Tv
        && ui.keys_shown()
        && crate::root::play_bar::focus(ui.owner) == Some(control)
}
/// Open the shared bar with Play/pause focused.
pub fn remote(ui: Ui) {
    show(ui, crate::root::play_bar::PlayBarCommand::Remote);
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
                crate::root::play_bar::command(
                    ui.owner,
                    crate::root::play_bar::PlayBarCommand::MoveFocus {
                        delta: if forward { 1 } else { -1 },
                        enabled,
                    },
                );
            }
        }
        Action::MoveDown => {
            if enabled(ui, Control::Timeline) {
                crate::root::play_bar::command(
                    ui.owner,
                    crate::root::play_bar::PlayBarCommand::FocusControl(Control::Timeline),
                );
            } else {
                used(ui);
            }
        }
        Action::MoveUp => {
            crate::root::play_bar::command(
                ui.owner,
                crate::root::play_bar::PlayBarCommand::FocusControl(Control::PlayPause),
            );
        }
        Action::Select | Action::ShowPanels => {
            if let Some(control) = crate::root::play_bar::focus_untracked(ui.owner) {
                activate(ui, control, None);
            }
        }
        Action::ShowControls if key == RemoteKey::Menu => crate::root::play_bar::hide(ui.owner),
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
fn play_again(owner: Owner) -> bool {
    let player = crate::root::player::player(owner);
    crate::playback::on_demand::active(owner)
        && player.main().finished.get()
        && player.main().native_published()
}

fn icon(ui: Ui, c: Control, window: Option<&nsh_core::element::desktop::WindowRef>) -> Icon {
    match c {
        Control::Mute
            if crate::root::media::is_muted(ui.owner)
                || crate::root::media::volume_level(ui.owner) == 0 =>
        {
            Icon::Muted
        }
        Control::Mute | Control::Volume => Icon::Volume,
        Control::Listen => Icon::Listen,
        Control::Channels => Icon::ChannelList,
        Control::Guide => Icon::Guide,
        Control::PreviousChannel => Icon::ChannelPrevious,
        Control::Rewind => Icon::Rewind,
        Control::PlayPause if crate::root::cast::paused(ui.owner) || play_again(ui.owner) => {
            Icon::Play
        }
        Control::PlayPause => Icon::Pause,
        Control::Forward => Icon::Forward,
        Control::NextChannel => Icon::ChannelNext,
        Control::Favorite
            if crate::root::player::playing(ui.owner)
                .is_some_and(|ch| crate::root::shared::favorites_contains(ui.owner, ch)) =>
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
        Control::Record if crate::root::recordings::recording_active(ui.owner) => {
            tr("Stop recording")
        }
        Control::Multiview if crate::playback::multiview::detour(ui.owner) => {
            tr("Back to multiview")
        }
        Control::PlayPause if play_again(ui.owner) => tr("Play again"),
        _ => tr(control_label(c)),
    }
}

/// The desktop's volume: press or drag along it.
fn volume(ui: Ui) -> View {
    let level = move || f32::from(crate::root::media::audible_volume(ui.owner)) / 100.0;
    let set = move |e: &TouchEvent| {
        if let Some(p) = e.points.iter().find(|p| p.changed) {
            let at = (p.location.x.0 / VOLUME_WIDTH * 100.0).round() as i32;
            crate::root::media::set_volume(ui.owner, at);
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
    crate::root::recordings::remember(
        ui.owner,
        Origin {
            channel,
            program_start: p.start,
        },
    );
    crate::root::menu::open_description(
        ui.owner,
        Origin {
            channel,
            program_start: p.start,
        },
    );
}
