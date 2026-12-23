//! The pointer's play bar at the bottom of full-screen video: on the
//! desktop the mouse moving over the video shows it, on a tablet a tap
//! (a click on the desktop) shows it and another hides it; it hides after
//! a few seconds without input, but not while the mouse rests on it nor
//! while a screen reader runs (`iptv_presentation::play_bar`). A TV opens the
//! same bar with OK or Menu and traverses its controls with the D-pad.

pub(crate) mod info;
#[cfg(feature = "mixed-screens")]
pub(crate) mod mixed;
mod progress;
mod strip;

use iptv_presentation::cast::{CastButton, DestinationLook};
use iptv_presentation::play_bar::Control;
use iptv_presentation::play_bar::layout::{self as order, Arrangement as Layout, Measures};
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_core::{Checked, TouchEvent};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::playback_words;
use crate::kit::ui_kit::icons::{self, Icon};
use crate::stores::play_bar::{BackDestination, PlayBarCommand, PlayBarStore};
use crate::theme::{RADIUS_LARGE, RESTING_ALPHA, TEXT_DISABLED_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
const PANEL_ALPHA: u8 = 0xE0;
/// Volume and window full screen are the app's on the desktop only
/// (Linux and macOS; Android keeps the system volume).
const DESKTOP: bool = crate::host::DESKTOP;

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
const LIVE_GAMES_LABEL_SIZE: f32 = 16.0;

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

/// Whether the bar has the desktop's own controls (the volume slider, the
/// window's full screen): a desktop build, not a TV or simulated mobile
/// host (whose devices have neither). The headless engine can report a mobile
/// OS while linking the desktop app.
pub(crate) fn desktop_controls() -> bool {
    let simulated_mobile = cfg!(feature = "test-support") && matches!(os(), Os::Android | Os::Ios);
    DESKTOP && !simulated_mobile && idiom() != Idiom::Tv && !crate::kit::scale::phone()
}

/// Keep enough room for the centered transport in tight windows.
pub(crate) fn bar_margin() -> f32 {
    let safe = safe_area();
    safe.left.0.max(safe.right.0)
        + if crate::kit::scale::phone() || crate::kit::viewport::size().width.0 < 360.0 {
            PHONE_BAR_MARGIN
        } else {
            BAR_MARGIN
        }
}

pub(crate) fn panel_padding() -> f32 {
    PANEL_PADDING
}

pub(crate) fn estimated_height(timeline: bool) -> f32 {
    let row = target();
    let extra = if timeline {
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

fn group_gap() -> f32 {
    if crate::kit::viewport::size().width.0 < 360.0 {
        4.0
    } else {
        GROUP_GAP
    }
}

pub(crate) fn measures(label_live_games: bool) -> Measures {
    let button = target();
    let live_games_extra = if label_live_games {
        let size = crate::kit::scale::text_room(LIVE_GAMES_LABEL_SIZE);
        let font = crate::kit::fonts::roboto_font(size);
        let width = measure_text(&font, control_label_tr(Control::LiveGames)).0;
        // Match the button's text metrics and leave room for the focus ring.
        (width.ceil() + 24.0 - button).max(1.0)
    } else {
        0.0
    };
    Measures {
        button,
        live_games_extra,
        volume: VOLUME_WIDTH,
        button_gap: BUTTON_GAP,
        group_gap: group_gap(),
    }
}

pub(crate) fn control_label(control: Control) -> &'static str {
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
        Control::LiveGames => crate::kit::i18n::key("Live games"),
        Control::Search => crate::kit::i18n::key("Search"),
        Control::Fullscreen => crate::kit::i18n::key("Full screen"),
        Control::Timeline => crate::kit::i18n::key("Playback position"),
    }
}

pub(crate) fn control_label_tr(control: Control) -> &'static str {
    tr(control_label(control))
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
        Control::LiveGames => "play-bar-live-games",
        Control::Search => "play-bar-search",
        Control::Fullscreen => "play-bar-fullscreen",
        Control::Timeline => "play-bar-seek",
    }
}

pub(super) fn focused(store: PlayBarStore, control: Control) -> bool {
    idiom() == Idiom::Tv && (store.hooks().keys_shown)() && store.focus() == Some(control)
}

pub fn layer(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    back_action: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    layer_with_controls(
        store,
        kit,
        touch,
        back_action,
        Transport::Native,
        native_controls,
    )
}

/// Decorative surfaces only. Neither player identity nor command handles cross
/// this renderer. The native parent remains mounted throughout a drag.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "mixed-screens", derive(JsObject))]
pub struct TransportFrame {
    pub part: String,
    pub label: String,
    pub end: String,
    pub fraction: f32,
    pub focused: bool,
    pub hovered: bool,
    pub disabled: bool,
    pub size: f32,
}

#[derive(Clone, Copy)]
enum Transport {
    Native,
    #[cfg(feature = "mixed-screens")]
    Mixed {
        surface: usize,
        renderer: Prop<Option<Renderer<TransportFrame>>>,
    },
}

impl Transport {
    fn active(self) -> bool {
        match self {
            Self::Native => false,
            #[cfg(feature = "mixed-screens")]
            Self::Mixed { renderer, .. } => renderer.get().is_some(),
        }
    }

    // Place decoration behind the native controls without contributing to
    // measured height, hit testing or the accessibility tree.
    fn paint(self, frame: impl Fn() -> TransportFrame + 'static) -> impl IntoElement {
        #[cfg(feature = "mixed-screens")]
        if let Self::Mixed { surface, renderer } = self {
            // One placement per mounted tile, even when keyed rows reorder.
            // Never use provider or channel identifiers as JS keys.
            let key = format!(
                "transport:{surface}:{}",
                crate::kit::presentation::placement()
            );
            return dynamic(move || {
                let render = renderer.get()?;
                Some(
                    render
                        .render(key.clone(), frame())
                        .absolute()
                        .inset_0()
                        .accessibility_elements_hidden(true)
                        .pointer_events(PointerEvents::None),
                )
            })
            .into_element();
        }
        let _ = frame;
        dynamic(|| None::<View>).into_element()
    }

    fn shell(self) -> impl IntoElement {
        self.paint(|| TransportFrame {
            part: "shell".into(),
            ..Default::default()
        })
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct MixedControls {
    pub(crate) surface: usize,
    pub(crate) actions: Prop<Option<Slot>>,
    pub(crate) transport: Prop<Option<Renderer<TransportFrame>>>,
    pub(crate) header: Prop<Option<Renderer<info::PlayBarHeaderFrame>>>,
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    controls: Option<MixedControls>,
    bind: impl Fn(mixed::Model) + Copy + 'static,
    ui_visible: impl Fn() -> bool + Copy + 'static,
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    back_action: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let Some(MixedControls {
        surface,
        actions,
        header: renderer,
        transport,
    }) = controls
    else {
        return layer(store, kit, touch, back_action).into_element();
    };
    layer_with_controls(
        store,
        kit,
        touch,
        back_action,
        Transport::Mixed {
            surface,
            renderer: transport,
        },
        move |store, kit, touch, layout, header| {
            let apple_picker = store.hooks().apple_airplay_picker;
            let actions = when(
                move || {
                    actions.get().is_some()
                        && !(layout.with(|l| l.row.contains(&Control::AirPlay)) && apple_picker())
                },
                move || {
                    bind(mixed::Model::mount(
                        store,
                        kit,
                        touch,
                        layout,
                        computed(ui_visible),
                    ));
                    actions.place(|slot| slot.w_full().h(px(target())))
                },
            )
            .otherwise(move || native_actions(store, kit, touch, layout));
            view()
                .gap(px(PANEL_GAP))
                .child(info::mixed(header, renderer, surface))
                .child(actions)
                .into_element()
        },
    )
    .into_element()
}

fn layer_with_controls(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    back_action: impl Fn() -> bool + Copy + 'static,
    transport: Transport,
    controls_view: impl Fn(PlayBarStore, Kit, TouchHook, Memo<Layout>, info::Header) -> AnyElement
    + Copy
    + 'static,
) -> impl IntoElement {
    let hooks = store.hooks();
    let shows_hook = hooks.shows.clone();
    // Back belongs to the pointer chrome: keys and auto-hide hide both.
    let shown = computed(move || shows_hook());
    let layer_hidden = hooks.layer_accessibility_hidden.clone();
    let back_controls = hooks.back_controls.clone();
    when(
        move || shown.get(),
        move || {
            let layer_hidden = layer_hidden.clone();
            let back_controls = back_controls.clone();
            view()
                .absolute()
                .inset_0()
                .test_id("play-bar-layer")
                .accessibility_elements_hidden(move || layer_hidden())
                .pointer_events(PointerEvents::BoxNone)
                .child(when(
                    move || back_controls(),
                    move || back(store, kit, touch, back_action, transport),
                ))
                .child(bar(store, kit, touch, transport, controls_view))
        },
    )
}

/// A tablet's way back from full-screen video, where an iPad's players
/// keep it: a round ‹ top left, with the bar.
fn back(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    back_action: impl Fn() -> bool + Copy + 'static,
    transport: Transport,
) -> impl IntoElement {
    let hooks = store.hooks();
    let back_destination = hooks.back_destination.clone();
    let hide_panels = hooks.hide_panels.clone();
    let side = target();
    let hovered = signal(false);
    view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .pl_safe_area_plus(px(20.0))
        .pt_safe_area_plus(px(16.0))
        // Only the button takes presses: around it they reach the video.
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .role(AccessibilityRole::Button)
                .size(px(side))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(side / 2.0))
                .bg(move || {
                    if transport.active() {
                        tint(WHITE, 0)
                    } else {
                        kit.with_theme(|t| tint(t.background.panel, PANEL_ALPHA))
                    }
                })
                .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
                .label(move || match back_destination() {
                    BackDestination::Multiview => tr("Multiview"),
                    BackDestination::Recordings => tr("Recordings"),
                    BackDestination::Movies => tr("Movies"),
                    BackDestination::Shows => tr("Shows"),
                    BackDestination::Sports => tr("Sports"),
                    BackDestination::Guide => tr("Guide"),
                })
                .on_press(move || {
                    touch.notify();
                    log::info!("iptv play bar: back");
                    hide_panels();
                    store.hide();
                    back_action();
                })
                .test_id("play-bar-back")
                .child(transport.paint(move || TransportFrame {
                    part: "back".into(),
                    hovered: hovered.get(),
                    size: side,
                    ..Default::default()
                }))
                .child(when(
                    move || !transport.active(),
                    move || {
                        svg(crate::kit::ui_kit::back_chevron())
                            .size(px((side * 0.55).round()))
                            .text_color(rgb(WHITE))
                    },
                )),
        )
}

/// The bar, made again when the screen turns from a phone's into a
/// tablet's or back (a foldable phone, unfolded): its buttons' side and
/// margins are read as it is made.
fn bar(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    transport: Transport,
    controls_view: impl Fn(PlayBarStore, Kit, TouchHook, Memo<Layout>, info::Header) -> AnyElement
    + Copy
    + 'static,
) -> impl IntoElement {
    when(
        move || store.strip_open(),
        move || strip::strip(store, kit, touch, transport),
    )
    .otherwise(move || {
        when(crate::kit::scale::phone, move || {
            bar_now(store, kit, touch, transport, controls_view)
        })
        .otherwise(move || bar_now(store, kit, touch, transport, controls_view))
    })
}

fn bar_now(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    transport: Transport,
    controls_view: impl Fn(PlayBarStore, Kit, TouchHook, Memo<Layout>, info::Header) -> AnyElement
    + Copy
    + 'static,
) -> impl IntoElement {
    let hooks = store.hooks();
    // Hidden, the bar is unmounted: forget its height, which a resize or a
    // text change meanwhile makes stale, until it lays out again.
    cleanup(move || {
        store.clear_size_if_live();
    });
    let layout_hook = hooks.layout.clone();
    let controls = computed(move || layout_hook());
    let show_timeline_fx = hooks.show_timeline.clone();
    let control_enabled_fx = hooks.control_enabled.clone();
    effect(move || {
        let focus = store.focus();
        let invalid = focus.is_some_and(|c| {
            if c == Control::Timeline {
                !show_timeline_fx() || !control_enabled_fx(Control::Timeline)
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
            store.command(PlayBarCommand::FocusControl(next));
        }
    });
    let panel = move || kit.with_theme(|t| tint(t.background.panel, PANEL_ALPHA));
    let show_timeline = hooks.show_timeline.clone();
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .px(move || px(bar_margin()))
        .pb_safe_area_plus(px(BAR_BOTTOM_MARGIN))
        .on_layout(move |b: &Bounds<Points>| {
            store.set_size(Some(b.size));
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
                .bg(move || {
                    if transport.active() {
                        tint(WHITE, 0)
                    } else {
                        panel()
                    }
                })
                .child(transport.shell())
                .on_mouse_enter(move |_: &MouseEvent| store.command(PlayBarCommand::Hover(true)))
                .on_mouse_leave(move |_: &MouseEvent| store.command(PlayBarCommand::Hover(false)))
                .child(controls_view(
                    store,
                    kit,
                    touch,
                    controls,
                    info::Header::new(store),
                ))
                .child(when(
                    move || show_timeline(),
                    move || progress::transport_line(store, kit, transport),
                )),
        )
}

fn native_controls(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    controls: Memo<Layout>,
    header: info::Header,
) -> AnyElement {
    view()
        .gap(px(PANEL_GAP))
        .child(info::native(header))
        .child(native_actions(store, kit, touch, controls))
        .into_element()
}

fn native_actions(store: PlayBarStore, kit: Kit, touch: TouchHook, controls: Memo<Layout>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(move || px(group_gap()))
        .child(side(
            store,
            controls,
            Edge::Leading,
            (
                order::ADJUST,
                group(store, kit, touch, controls, order::ADJUST),
            ),
            (
                order::BROWSE,
                group(store, kit, touch, controls, order::BROWSE),
            ),
        ))
        .child(group(store, kit, touch, controls, order::TRANSPORT))
        .child(side(
            store,
            controls,
            Edge::Trailing,
            (
                order::PROGRAM,
                group(store, kit, touch, controls, order::PROGRAM),
            ),
            (order::VIEW, group(store, kit, touch, controls, order::VIEW)),
        ))
}

/// The native pointer policy also applies to a TSX press.
fn press_control(
    store: PlayBarStore,
    touch: TouchHook,
    control: Control,
    window: Option<nsh_core::element::desktop::WindowRef>,
) {
    let hooks = store.hooks();
    // Keep pending_zap intact across rapid channel-button taps (and
    // opening More when the pair overflows there).
    if matches!(
        control,
        Control::PreviousChannel | Control::NextChannel | Control::More
    ) {
        (hooks.touch_zap_touched)();
    } else {
        touch.notify();
    }
    (hooks.activate)(control, window);
}

fn button_accessibility(
    store: PlayBarStore,
    hooks: &crate::stores::play_bar::PlayBarHooks,
    control: Control,
) -> AccessibilityState {
    AccessibilityState {
        busy: match control {
            Control::Cast | Control::AirPlay => (hooks.cast_is_busy)(),
            // A press waiting for the handoff or the receiver.
            Control::PlayPause => (hooks.cast_paused_intent)(),
            _ => false,
        },
        selected: focused(store, control),
        has_popup: control == Control::More,
        expanded: (control == Control::More).then(|| (hooks.chooser_is_more)()),
        pressed: match control {
            // Pressed goes with the Pause icon.
            Control::PlayPause => Some(if icon(store, control, None) == Icon::Play {
                Checked::False
            } else {
                Checked::True
            }),
            Control::Record => Some(if (hooks.recording_active)() {
                Checked::True
            } else {
                Checked::False
            }),
            _ => None,
        },
        ..Default::default()
    }
}

/// Use only spare width on the trailing side. Borrowing from the leading
/// half would move the transport even when the whole row still fits.
fn record_caption(store: PlayBarStore, layout: Memo<Layout>) -> Option<(String, f32)> {
    if !layout.with(|l| l.row.contains(&Control::Record)) {
        return None;
    }
    let end = (store.hooks().record_end)()?;
    let label = format!("{} → {end}", control_label_tr(Control::Record));
    let font = crate::kit::fonts::roboto_font(crate::kit::scale::text_room(LIVE_GAMES_LABEL_SIZE));
    let extra = (measure_text(&font, &label).0.ceil() + 24.0 - target()).max(0.0);
    let width = store
        .size()
        .map_or_else(|| crate::kit::viewport::size().width.0, |s| s.width.0);
    let room = width - 2.0 * (bar_margin() + panel_padding());
    let fits = layout.with(|l| {
        let size = measures(l.label_live_games);
        let transport = size.group(order::TRANSPORT, &l.row);
        let spare = room - transport - 2.0 * size.group_gap;
        let leading = size.side(order::ADJUST, order::BROWSE, &l.row);
        let trailing = size.side(order::PROGRAM, order::VIEW, &l.row);
        trailing + extra <= spare - leading.max(spare / 2.0)
    });
    fits.then_some((label, extra))
}

/// An icon button shared by touch, pointer and D-pad. Admission and actions
/// are resolved from the same stable identity on every input path.
fn button(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    control: Control,
    layout: Memo<Layout>,
) -> View {
    let size = target();
    let caption = computed(move || match control {
        Control::Record => record_caption(store, layout),
        Control::LiveGames if layout.with(|l| l.label_live_games) => Some((
            control_label_tr(control).to_owned(),
            measures(true).live_games_extra,
        )),
        _ => None,
    });
    let hooks = store.hooks();
    // Apple's own button lies over Patina's AirPlay icon and takes its
    // clicks and its screen reader focus (`screens::airplay::overlay`).
    let apple_picker = control == Control::AirPlay && (hooks.apple_airplay_picker)();
    let target_window = matches!(control, Control::More | Control::Fullscreen)
        .then(nsh_core::element::desktop::current_window);
    let icon_window = target_window.clone();
    let accessibility_hooks = hooks.clone();
    let control_shown = hooks.control_shown.clone();
    let recording_active_color = hooks.recording_active.clone();
    let control_label_hook = hooks.control_label.clone();
    let multiview_disabled_reason = hooks.multiview_disabled_reason.clone();
    let control_enabled = hooks.control_enabled.clone();
    let airplay_overlay = hooks.airplay_overlay.clone();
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
        .disabled(move || !control_shown(control))
        .accessibility_state(move || button_accessibility(store, &accessibility_hooks, control))
        .flex_shrink_0()
        .w(move || px(size + caption.with(|c| c.as_ref().map_or(0.0, |(_, extra)| *extra))))
        .h(px(size))
        .rounded(px(size / 2.0))
        .border(px(2.0))
        .border_color(move || {
            kit.with_theme(|t| {
                tint(
                    t.accent.light,
                    if focused(store, control) || destination_open(store, control) {
                        255
                    } else {
                        0
                    },
                )
            })
        })
        .items_center()
        .justify_center()
        .label(move || control_label_hook(control))
        // Why a control drawn disabled cannot act, said on focus (#279).
        .optional_accessibility_description(move || {
            if control == Control::Record {
                return caption.get().map(|(text, _)| SharedString::from(text));
            }
            (control == Control::Multiview)
                .then(|| multiview_disabled_reason().map(playback_words::reason))
                .flatten()
                .map(SharedString::from)
        })
        .hover(|s| s.bg(tint(WHITE, RESTING_ALPHA * 3)))
        .on_press(move || press_control(store, touch, control, target_window.clone()))
        .child(when(
            move || caption.with(Option::is_some),
            move || {
                text(move || caption.get().map_or_else(String::new, |(text, _)| text))
                    .test_id(if control == Control::Record {
                        "bar-record-end"
                    } else {
                        "play-bar-live-games-label"
                    })
                    .number_of_lines(1)
                    .font_family(crate::kit::fonts::SANS)
                    .text_size(move || crate::kit::scale::font_px(LIVE_GAMES_LABEL_SIZE))
                    .text_color(rgb(WHITE))
                    .accessible(false)
            },
        ))
        .child(when(
            move || caption.with(Option::is_none),
            move || {
                let recording_active_color = recording_active_color.clone();
                let control_enabled = control_enabled.clone();
                let icon_window = icon_window.clone();
                svg(move || icons::src(icon(store, control, icon_window.as_ref())))
                    .size(px(size * 0.55))
                    .text_color(move || {
                        tint(
                            if control == Control::Record && recording_active_color() {
                                crate::theme::RECORDING
                            } else if destination_active(store, control) {
                                kit.with_theme(|t| t.accent.light)
                            } else {
                                WHITE
                            },
                            if control_enabled(control) {
                                0xFF
                            } else {
                                TEXT_DISABLED_ALPHA
                            },
                        )
                    })
            },
        ));
    if control == Control::PlayPause {
        button.bg(tint(WHITE, RESTING_ALPHA * 2))
    } else if apple_picker {
        button.child(airplay_overlay(size))
    } else {
        button
    }
}

/// Beside each other (macOS), Cast's chooser or Apple's AirPlay menu open
/// from its button keeps that button's focused look meanwhile.
fn destination_open(store: PlayBarStore, control: Control) -> bool {
    destination(store, control).open
}

/// Its destination plays the channel: the icon takes the accent color.
fn destination_active(store: PlayBarStore, control: Control) -> bool {
    destination(store, control).active
}

/// Cast decides how its two buttons look.
fn destination(store: PlayBarStore, control: Control) -> DestinationLook {
    let button = match control {
        Control::Cast => CastButton::Cast,
        Control::AirPlay => CastButton::AirPlay,
        _ => return DestinationLook::default(),
    };
    (store.hooks().cast_destination)(button)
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
    store: PlayBarStore,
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
    let side = view().flex_row().items_center().flex_1().min_w(move || {
        let extra = match edge {
            Edge::Leading => 0.0,
            Edge::Trailing => record_caption(store, controls).map_or(0.0, |(_, extra)| extra),
        };
        px(controls.with(|l| measures(l.label_live_games).side(leading, trailing, &l.row)) + extra)
    });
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
fn group(
    store: PlayBarStore,
    kit: Kit,
    touch: TouchHook,
    controls: Memo<Layout>,
    candidates: &'static [Control],
) -> View {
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
                        return volume(store, || true);
                    }
                    button(store, kit, touch, c, controls)
                },
            )
        }))
}

fn icon(
    store: PlayBarStore,
    c: Control,
    window: Option<&nsh_core::element::desktop::WindowRef>,
) -> Icon {
    let hooks = store.hooks();
    match c {
        Control::Mute if (hooks.is_muted)() || (hooks.volume_level)() == 0 => Icon::Muted,
        Control::Mute | Control::Volume => Icon::Volume,
        Control::Listen => Icon::Listen,
        Control::Channels => Icon::ChannelList,
        Control::Search => Icon::Search,
        Control::Guide => Icon::Guide,
        Control::LiveGames => Icon::LiveGames,
        Control::PreviousChannel => Icon::ChannelPrevious,
        Control::Rewind => Icon::Rewind,
        Control::PlayPause if (hooks.cast_paused)() || (hooks.play_again)() => Icon::Play,
        Control::PlayPause => Icon::Pause,
        Control::Forward => Icon::Forward,
        Control::NextChannel => Icon::ChannelNext,
        Control::Favorite if (hooks.is_favorite)() => Icon::StarFilled,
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

/// The desktop's volume: press or drag along it.
fn volume(store: PlayBarStore, current: impl Fn() -> bool + 'static) -> View {
    let hooks = store.hooks();
    let audible_volume = hooks.audible_volume.clone();
    let set_volume = hooks.set_volume.clone();
    let level = move || f32::from(audible_volume()) / 100.0;
    let set = move |e: &TouchEvent| {
        if current()
            && let Some(p) = e.points.iter().find(|p| p.changed)
        {
            let at = (p.location.x.0 / VOLUME_WIDTH * 100.0).round() as i32;
            set_volume(at);
            store.command(PlayBarCommand::Used);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::play_bar::PlayBarHooks;
    use nsh_core::element::Root;
    use std::rc::Rc;

    struct NoTimers;

    impl crate::stores::play_bar::PlayBarPort for NoTimers {
        fn now_ms(&self) -> u64 {
            0
        }

        fn schedule_timeout(&self, _: std::time::Duration, _: Box<dyn FnOnce()>) {}
    }

    #[component]
    fn FinishedTitleButton() -> impl IntoElement {
        play_pause(true)
    }

    #[component]
    fn PlayingTitleButton() -> impl IntoElement {
        play_pause(false)
    }

    /// The play button of a title that has finished, or of one still playing.
    fn play_pause(finished: bool) -> View {
        use crate::kit::facts::{InputFacts, ThemeFacts};

        crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        // A finished title offers play again; no cast is paused either way.
        let play_again: Rc<dyn Fn() -> bool> = Rc::new(move || finished);
        let store = PlayBarStore::new(
            NoTimers,
            PlayBarHooks {
                control_shown: Rc::new(|_| true),
                control_enabled: Rc::new(|_| true),
                control_label: Rc::new(|_| "Play again"),
                play_again,
                ..crate::stores::fakes::play_bar::hooks()
            },
        );
        let drawn = if finished { Icon::Play } else { Icon::Pause };
        assert_eq!(icon(store, Control::PlayPause, None), drawn);
        button(
            store,
            kit,
            TouchHook::new(|| {}),
            Control::PlayPause,
            computed(Layout::default),
        )
    }

    fn reported_pressed(root: Root) -> Option<nsh_core::Checked> {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(root),
        )
        .unwrap();
        app.wait_for("id:play-bar-play-pause").unwrap();
        app.screen()
            .accessibility_state("id:play-bar-play-pause")
            .unwrap()
            .pressed
    }

    /// Pressed goes with the Pause icon: a button that draws Play is not.
    #[test]
    fn a_finished_title_draws_play_and_does_not_report_pressed() {
        assert_eq!(
            reported_pressed(Root::of::<PlayingTitleButton>()),
            Some(nsh_core::Checked::True)
        );
        assert_eq!(
            reported_pressed(Root::of::<FinishedTitleButton>()),
            Some(nsh_core::Checked::False)
        );
    }
}
