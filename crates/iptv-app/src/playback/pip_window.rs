//! The desktops' picture-in-picture window (`pip.rs`,
//! `iptv_presentation::pip_window`): the window the viewer was in, made
//! small and floating. The main window ([`bind_main`]) and every player
//! window (`player_windows.rs`) do the same: no window of its own opens,
//! nothing is left behind, and the player and its stream stay the same.
//!
//! The window is titled as browsers title theirs, so the desktop's rules
//! for those apply (Hyprland's Omarchy defaults float, pin and place a
//! window titled so; GNOME and KDE users keep similar ones). It asks to
//! float above the others on every workspace (macOS's and Windows'
//! floating level; X11's keep-above, `iptv_player_mpv::compact_main_window`
//! and `mpv/gtk_pip.rs`; on Wayland only the compositor can), without a
//! frame, resizable, at [`WIDTH`] points in the stream's shape. The main
//! window's goes to the bottom right corner of its display where the
//! platform places windows (macOS, Windows), apart from player windows'
//! (they stay where they were); Hyprland gives each compact window a slot
//! of its own.
//!
//! Over the video, [`chrome`]: while the pointer moves over it, back to
//! the window ⇱, close ✕, play/pause, the previous and next channel, and
//! Listen to this while it is not heard. While other players play too
//! (player windows, #135), a badge in its bottom left corner always says
//! whether it is heard (its title cannot). Dragging it moves it (a window
//! drag region; elsewhere the compositor's own move, Super+drag); a double
//! click or Escape brings the window back as it was; its ✕, or the system
//! closing it (Super+W, Alt+F4), stops its playback: the main window comes
//! back on its guide, a player window closes.

#[cfg(any(test, not(all(patina_embedded_ui, feature = "mixed-screens"))))]
mod native;

use crate::kit::facts::TouchHook;
use crate::kit::i18n::tr;
use crate::stores::pip::PipStore;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use iptv_player_mpv::pip_window::{TITLE, WIDTH};
use iptv_presentation::pip_window::{self as pw, Hover};
use nsh_core::desktop::{
    WindowAttributes, WindowFrame, WindowFrameStyle, WindowLevel, WindowMode, WindowPlacement,
    Workspaces,
};
use nsh_core::element::desktop::{WindowRef, display};
use nsh_core::prelude::*;

use crate::kit::ui_kit::icons::Icon;

/// Its distance from the display's usable edges where it can be placed.
const MARGIN: f32 = 24.0;
/// The smallest a compact window gets (points).
const COMPACT_MIN: (f32, f32) = (240.0, 135.0);
/// The main window's title outside picture in picture (`main.rs`).
const MAIN_TITLE: &str = "Patina";

/// A window's attributes in its compact presentation, or back as it was
/// (`normal_min`: its smallest size then). Escape is a window-local key
/// binding that leaves compact, never the system's close.
pub(crate) fn window_attributes(
    compact: bool,
    normal_min: Option<nsh_core::Size<nsh_core::Points>>,
) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.frame = Some(if compact {
        WindowFrameStyle::None
    } else {
        WindowFrameStyle::Default
    });
    attributes.level = Some(if compact {
        WindowLevel::Floating
    } else {
        WindowLevel::Normal
    });
    attributes.workspaces = Some(if compact {
        Workspaces::All
    } else {
        Workspaces::Current
    });
    attributes.taskbar = Some(!compact);
    // GTK's frameless window already hides these buttons. Changing their
    // policy swaps the title bar and destroys the player's GL context.
    if !crate::host::LINUX {
        attributes.minimizable = Some(!compact);
        attributes.maximizable = Some(!compact);
    }
    attributes.close_on_escape = Some(false);
    attributes.min_size = Some(if compact {
        Some(nsh_core::Size::new(px(COMPACT_MIN.0), px(COMPACT_MIN.1)))
    } else {
        normal_min
    });
    attributes
}

type CompactApplied = Rc<dyn Fn(Option<(f32, f32)>)>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CompactPlacement {
    #[default]
    Native,
    HyprlandLegacy,
    Hyprland,
}

/// A window's compact presentation, applied once it is out of the
/// operating system's full screen: at once when it is not in it, else when
/// it has left it. macOS leaves full screen asynchronously, and a style or
/// frame set on the way is lost (AppKit restores the frame it had before).
#[derive(Clone)]
pub(crate) struct Compacting {
    pending: Rc<RefCell<Option<Pending>>>,
    restore_after_fullscreen: Rc<Cell<bool>>,
    main_placement: Option<Rc<Cell<CompactPlacement>>>,
    restore_generation: Rc<Cell<u64>>,
    on_applied: CompactApplied,
}

/// What waits for a window to leave the operating system's full screen.
enum Pending {
    /// Its compact presentation, at this frame.
    Enter(WindowAttributes, WindowFrame),
    /// Back as it was (left compact before that applied): its attributes,
    /// then its placement (full screen again, maximized or where it was).
    Leave(WindowAttributes, Option<WindowPlacement>),
}

impl Compacting {
    /// Tracks a window's compact presentation and notifies `on_applied` once
    /// each enter (`Some((width, height))`) or leave (`None`) has actually been
    /// applied to the native window.
    pub(crate) fn new(on_applied: impl Fn(Option<(f32, f32)>) + 'static) -> Self {
        Self {
            pending: Rc::new(RefCell::new(None)),
            restore_after_fullscreen: Rc::new(Cell::new(false)),
            main_placement: None,
            restore_generation: Rc::new(Cell::new(0)),
            on_applied: Rc::new(on_applied),
        }
    }

    /// Applies what waits once `window` reports leaving full screen.
    pub(crate) fn watch(&self, window: &WindowRef) {
        let compacting = self.clone();
        let target = window.clone();
        window.on_mode_change(move |mode, _| {
            if mode == WindowMode::FullScreen {
                return;
            }
            let waiting = compacting.pending.borrow_mut().take();
            match waiting {
                Some(Pending::Enter(attributes, frame)) => {
                    compacting.restore_after_fullscreen.set(false);
                    let size = frame.width.zip(frame.height).map(|(w, h)| (w.0, h.0));
                    target.set(attributes);
                    if compacting.placement() == CompactPlacement::Native {
                        target.set_bounds(frame);
                    }
                    (compacting.on_applied)(size);
                }
                Some(Pending::Leave(attributes, placement)) => {
                    compacting.leave(&target, attributes, placement);
                }
                None if compacting.restore_after_fullscreen.replace(false) => {
                    (compacting.on_applied)(None);
                }
                None => {}
            }
        });
    }

    /// `window` turns compact with `attributes` at `frame`.
    pub(crate) fn enter(
        &self,
        window: &WindowRef,
        attributes: WindowAttributes,
        frame: WindowFrame,
    ) {
        self.restore_after_fullscreen.set(false);
        self.restore_generation
            .set(self.restore_generation.get().wrapping_add(1));
        if let Some(placement) = &self.main_placement {
            placement.set(if !iptv_player_mpv::hyprland_places_compact_window() {
                CompactPlacement::Native
            } else if iptv_player_mpv::hyprland_supports_addressed_modes() {
                CompactPlacement::Hyprland
            } else {
                CompactPlacement::HyprlandLegacy
            });
        }
        if window
            .state()
            .is_some_and(|s| s.mode == WindowMode::FullScreen)
        {
            *self.pending.borrow_mut() = Some(Pending::Enter(attributes, frame));
            window.set_mode(WindowMode::Normal);
            return;
        }
        let size = frame.width.zip(frame.height).map(|(w, h)| (w.0, h.0));
        window.set(attributes);
        if self.placement() != CompactPlacement::Hyprland {
            window.set_mode(WindowMode::Normal);
        }
        if self.placement() == CompactPlacement::Native {
            window.set_bounds(frame);
        }
        (self.on_applied)(size);
    }

    /// `window` leaves compact, back with `attributes` at `placement`.
    /// While it is still leaving full screen for a compact presentation
    /// not applied yet, that waits too: a placement set on the way is lost.
    pub(crate) fn leave(
        &self,
        window: &WindowRef,
        attributes: WindowAttributes,
        placement: Option<WindowPlacement>,
    ) {
        let mut pending = self.pending.borrow_mut();
        if pending.is_some() {
            *pending = Some(Pending::Leave(attributes, placement));
            return;
        }
        drop(pending);
        if let Some(placement) = placement
            && placement.mode != WindowMode::Normal
            && (self.placement() != CompactPlacement::Hyprland
                || placement.mode == WindowMode::FullScreen)
            && self.restore_after_unpin(window, placement, &attributes)
        {
            return;
        }
        window.set(attributes);
        self.apply_placement(window, placement);
    }

    fn apply_placement(&self, window: &WindowRef, placement: Option<WindowPlacement>) {
        self.restore_after_fullscreen
            .set(placement.is_some_and(|p| p.mode == WindowMode::FullScreen));
        if let Some(placement) = placement {
            match (self.placement(), placement.mode) {
                (CompactPlacement::Native, _) => window.set_placement(placement),
                (_, WindowMode::FullScreen)
                | (CompactPlacement::HyprlandLegacy, WindowMode::Maximized) => {
                    window.set_mode(placement.mode);
                }
                _ => {}
            }
        }
        (self.on_applied)(None);
    }

    fn placement(&self) -> CompactPlacement {
        self.main_placement
            .as_deref()
            .map(Cell::get)
            .unwrap_or_default()
    }

    fn restore_after_unpin(
        &self,
        window: &WindowRef,
        placement: WindowPlacement,
        attributes: &WindowAttributes,
    ) -> bool {
        let Some(title) = attributes.title.as_ref() else {
            return false;
        };
        // An idle auxiliary window can share the main title. Use an
        // invisible separator while the window is still frameless.
        let restoring_title = format!("{title}\u{2063}");
        // Hyprland can refuse fullscreen while the compact window is pinned.
        // Restore the saved mode once the compositor has processed the unpin.
        let (complete, restored) = futures_channel::oneshot::channel();
        if !iptv_player_mpv::restore_hyprland_compact_window(
            restoring_title.clone(),
            move |restored| {
                let _ = complete.send(restored);
            },
        ) {
            return false;
        }
        let mut transition = WindowAttributes::default();
        transition.title = Some(restoring_title);
        window.set(transition);
        let attributes = attributes.clone();
        let compacting = self.clone();
        let generation = self.restore_generation.get();
        let window = window.clone();
        drop(spawn(async move {
            let confirmed = matches!(restored.await, Ok(true));
            if compacting.restore_generation.get() == generation {
                window.set(attributes);
                if !confirmed {
                    log::debug!("iptv pip: compositor could not confirm the window restore");
                }
                compacting.apply_placement(&window, Some(placement));
            }
        }));
        true
    }
}

/// The main window turns into the compact window while its player is in
/// picture in picture, and back where and as it was (maximized or full
/// screen too) when it leaves.
pub fn bind_main(store: PipStore) {
    if !crate::host::DESKTOP {
        return;
    }
    let saved = Cell::new(None);
    let was = Cell::new(false);
    let compacting = Compacting {
        main_placement: Some(Rc::new(Cell::default())),
        ..Compacting::new(iptv_player_mpv::compact_main_window)
    };
    crate::wiring::navigation::with_window(|window| compacting.watch(window));
    effect(move || {
        let compact = store.in_window();
        if was.replace(compact) == compact {
            return;
        }
        untracked(|| {
            let size = size_for(store.video_size());
            crate::wiring::navigation::with_window(|window| {
                let mut attributes = window_attributes(compact, None);
                attributes.title = Some(if compact { TITLE } else { MAIN_TITLE }.to_owned());
                if compact {
                    let state = window.state();
                    saved.set(state.as_ref().map(|s| s.placement));
                    let at = corner(state.as_ref(), size);
                    compacting.enter(
                        window,
                        attributes,
                        WindowFrame {
                            x: at.map(|(x, _)| px(x)),
                            y: at.map(|(_, y)| px(y)),
                            width: Some(px(size.0)),
                            height: Some(px(size.1)),
                            ..Default::default()
                        },
                    );
                } else {
                    compacting.leave(window, attributes, saved.take());
                }
                window.focus();
            });
        });
    });
}

/// Where a compact main window of `size` goes: the bottom right corner of
/// its display, where the platform reports displays.
fn corner(state: Option<&nsh_core::desktop::WindowState>, size: (f32, f32)) -> Option<(f32, f32)> {
    let state = state?;
    let area = display(state.display?)?.visible_bounds;
    let x = area.origin.x.0 + area.size.width.0 - size.0 - MARGIN;
    let y = area.origin.y.0 + area.size.height.0 - size.1 - MARGIN;
    Some((x.max(area.origin.x.0), y.max(area.origin.y.0)))
}

/// The compact controls over a window's video, which stays mounted while
/// they come and go.
pub(crate) fn chrome(
    #[cfg_attr(not(feature = "mixed-screens"), allow(unused_variables))] surface: usize,
    store: PipStore,
    touch: TouchHook,
) -> impl IntoElement {
    // Escape in the main window while it is compact brings it back (a
    // player window binds its own, `player_windows.rs`). The key is this
    // binding's: no Back goes on to the window it restores
    // (`pip_control.rs` checks the video is still full screen).
    if store.is_main_window() {
        on_key("escape", move |_| {
            store.exit_back_to_app();
        });
    }
    let hover = signal(Hover::default());
    let shown = signal(false);
    let drags = signal(true);
    let last = Cell::new(None::<(f32, f32)>);
    view()
        .absolute()
        .inset_0()
        .on_mouse_enter(move |_: &MouseEvent| pointer_moved(store, hover, shown))
        .on_mouse_move(move |e: &MouseEvent| {
            let at = (e.page_position.x.0, e.page_position.y.0);
            // A redraw under a resting pointer reports it again.
            let moved = last
                .replace(Some(at))
                .is_none_or(|(x, y)| (x - at.0).abs() + (y - at.1).abs() >= 2.0);
            if moved {
                pointer_moved(store, hover, shown);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            hover.update(Hover::left);
            shown.set(false);
        })
        .child(
            view()
                .test_id("pip-video")
                .absolute()
                .inset_0()
                .label(move || tr("Video"))
                .window_drag(move || drags.get())
                .on_press(move |e: &PressEvent| clicked(store, touch, hover, drags, e.clicks)),
        )
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                mixed_controls(
                    surface,
                    crate::wiring::navigation::pip_controls_renderer(),
                    move |model| crate::wiring::navigation::bind_pip_controls(surface, model),
                    store,
                    shown,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                native::chrome(store, shown, touch)
            }
        })
}

#[derive(Clone, Copy)]
pub(super) struct SoundBadge {
    pub(super) id: &'static str,
    pub(super) label: fn() -> &'static str,
    pub(super) icon: Icon,
}

pub(super) fn sound_badge_state(store: PipStore) -> Option<SoundBadge> {
    store.listen_choice().then(|| {
        if store.listen_sounding() {
            SoundBadge {
                id: "pip-heard",
                label: || tr("Sound on"),
                icon: Icon::Volume,
            }
        } else {
            SoundBadge {
                id: "pip-muted",
                label: || tr("Muted"),
                icon: Icon::Muted,
            }
        }
    })
}

/// The pointer moved over the window: the controls show, and hide after
/// a while without movement.
fn pointer_moved(store: PipStore, hover: Signal<Hover>, shown: Signal<bool>) {
    let now = store.now_ms();
    let mut next = hover.get_untracked();
    next.moved(now);
    hover.set(next);
    shown.set(true);
    // When they hide unless it moves again (`Hover::hide_at_ms`).
    let _task = set_timeout(Duration::from_millis(pw::HIDE_AFTER_MS), move || {
        let now = store.now_ms();
        if untracked(|| hover.try_get()).is_some_and(|h| !h.shows(now)) {
            shown.try_set(false);
        }
    });
}

/// A click on the video: the second of a double click goes back to the
/// app; after the first, presses are clicks (not drags) for a moment.
fn clicked(
    store: PipStore,
    touch: TouchHook,
    hover: Signal<Hover>,
    drags: Signal<bool>,
    clicks: u32,
) {
    touch.notify();
    let now = store.now_ms();
    let mut next = hover.get_untracked();
    let double = next.click(now);
    hover.set(next);
    if double || clicks >= 2 {
        store.exit_back_to_app();
        return;
    }
    drags.set(false);
    // Once it can no longer become a double click
    // (`Hover::drags_again_at_ms`).
    let _task = set_timeout(Duration::from_millis(pw::DOUBLE_CLICK_MS + 1), move || {
        let now = store.now_ms();
        if untracked(|| hover.try_get()).is_some_and(|h| h.drags(now)) {
            drags.try_set(true);
        }
    });
}

/// The window's size when it opens (points): [`WIDTH`] wide, the stream's
/// shape (16:9 until it is known, kept between 4:3 and 21:9), rounded to
/// whole points.
pub fn size_for(video: Option<(u32, u32)>) -> (f32, f32) {
    let aspect = video
        .filter(|(w, h)| *w > 0 && *h > 0)
        .map_or(16.0 / 9.0, |(w, h)| w as f32 / h as f32)
        .clamp(4.0 / 3.0, 21.0 / 9.0);
    (WIDTH, (WIDTH / aspect).round())
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, Default, JsObject)]
pub struct PipControlsFrame {
    /// Whether the hover controls are open. The badge follows the mount.
    pub open: bool,
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub sound_badge_id: String,
    pub sound_badge_label: String,
    pub sound_badge_icon: String,
    pub back_label: String,
    pub back_icon: String,
    pub close_label: String,
    pub close_icon: String,
    pub listen_visible: bool,
    pub listen_label: String,
    pub listen_icon: String,
    pub zappable: bool,
    pub previous_label: String,
    pub previous_icon: String,
    pub play_label: String,
    pub play_icon: String,
    pub next_label: String,
    pub next_icon: String,
    pub scrim_bg: String,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PipControlAction {
    Back = 1,
    Close = 2,
    Listen = 3,
    Previous = 4,
    PlayPause = 5,
    Next = 6,
}

#[cfg(feature = "mixed-screens")]
impl PipControlAction {
    pub(crate) fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Back),
            2 => Some(Self::Close),
            3 => Some(Self::Listen),
            4 => Some(Self::Previous),
            5 => Some(Self::PlayPause),
            6 => Some(Self::Next),
            _ => None,
        }
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PipControlsProjection {
    // A retune can preserve every visible control. Keep its identity in the
    // command version without sending it to the renderer.
    playback: Option<(u64, u64)>,
    controls_visible: bool,
    pub(crate) listen_visible: bool,
    pub(crate) zappable: bool,
    pub(crate) paused: bool,
}

#[cfg(feature = "mixed-screens")]
impl PipControlsProjection {
    pub(crate) fn resolve(
        self,
        action: PipControlAction,
    ) -> Option<impl FnOnce(PipControlsModel) + 'static> {
        let allowed = match action {
            PipControlAction::Back | PipControlAction::Close | PipControlAction::PlayPause => true,
            PipControlAction::Listen => self.listen_visible,
            PipControlAction::Previous | PipControlAction::Next => self.zappable,
        };
        (self.controls_visible && allowed).then_some(move |model: PipControlsModel| {
            if !model.store.in_window_untracked() {
                return;
            }
            match action {
                PipControlAction::Back => {
                    log::info!("iptv pip window: pip-back");
                    model.touch.notify();
                    model.store.exit_back_to_app();
                }
                PipControlAction::Close => {
                    log::info!("iptv pip window: pip-close");
                    model.touch.notify();
                    model.store.exit_close();
                }
                PipControlAction::Listen => {
                    log::info!("iptv pip window: pip-listen");
                    model.store.listen_select();
                }
                PipControlAction::Previous => {
                    log::info!("iptv pip window: pip-previous");
                    model.touch.notify();
                    model.store.zap(-1);
                }
                PipControlAction::PlayPause => {
                    log::info!("iptv pip window: pip-play");
                    model.touch.notify();
                    model.store.toggle_paused();
                }
                PipControlAction::Next => {
                    log::info!("iptv pip window: pip-next");
                    model.touch.notify();
                    model.store.zap(1);
                }
            }
        })
    }

    pub(crate) fn to_frame(self, surface: u32, mount: u32, version: u32) -> PipControlsFrame {
        PipControlsFrame {
            open: mount != 0 && self.controls_visible,
            surface,
            mount,
            version,
            sound_badge_id: String::new(),
            sound_badge_label: String::new(),
            sound_badge_icon: String::new(),
            back_label: tr("Back to the app").into(),
            back_icon: pip_icon(Icon::BackToApp),
            close_label: tr("Close").into(),
            close_icon: pip_icon(Icon::Close),
            listen_visible: self.listen_visible,
            listen_label: tr("Listen to this").into(),
            listen_icon: pip_icon(Icon::Volume),
            zappable: self.zappable,
            previous_label: tr("Previous channel").into(),
            previous_icon: pip_icon(Icon::ChannelPrevious),
            play_label: if self.paused {
                tr("Play").into()
            } else {
                tr("Pause").into()
            },
            play_icon: pip_icon(if self.paused { Icon::Play } else { Icon::Pause }),
            next_label: tr("Next channel").into(),
            next_icon: pip_icon(Icon::ChannelNext),
            scrim_bg: "#00000040".into(),
        }
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct PipControlsModel {
    pub(crate) store: PipStore,
    pub(crate) shown: Signal<bool>,
    pub(crate) touch: TouchHook,
}

#[cfg(feature = "mixed-screens")]
impl PipControlsModel {
    pub(crate) fn visible(self) -> bool {
        self.store.in_window()
    }

    // Sound output can change without changing the target or eligibility of a press.
    pub(crate) fn paint(self, frame: &mut PipControlsFrame) {
        if let Some(badge) = sound_badge_state(self.store) {
            frame.sound_badge_id = badge.id.into();
            frame.sound_badge_label = (badge.label)().into();
            frame.sound_badge_icon = pip_icon(badge.icon);
        }
    }

    pub(crate) fn project(self) -> PipControlsProjection {
        PipControlsProjection {
            playback: self.store.playback_identity(),
            controls_visible: self.shown.get(),
            listen_visible: self.store.listen_choice() && !self.store.listen_heard(),
            zappable: self.store.zappable(),
            paused: self.store.paused(),
        }
    }
}

#[cfg(feature = "mixed-screens")]
fn pip_icon(which: Icon) -> String {
    crate::kit::ui_kit::icons::markup(which).replace("currentColor", "#FFFFFF")
}

#[cfg(feature = "mixed-screens")]
pub(crate) type PipControlsRenderer = Prop<Option<Renderer<PipControlsFrame>>>;

#[cfg(feature = "mixed-screens")]
fn mount_mixed(
    surface: usize,
    render: PipControlsRenderer,
    bind: impl Fn(PipControlsModel) -> Memo<PipControlsFrame> + Copy + 'static,
    model: PipControlsModel,
) -> impl IntoElement {
    let frame = bind(model);
    dynamic(move || {
        let render = render.get()?;
        let frame = frame.get();
        (frame.mount != 0).then(|| {
            let key = format!("pip-controls:{surface}");
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    render
                        .render(key, frame)
                        .absolute()
                        .inset_0()
                        .pointer_events(PointerEvents::BoxNone),
                )
        })
    })
}

#[cfg(feature = "mixed-screens")]
fn embedded_fallback(shown: Signal<bool>) -> AnyElement {
    when(
        move || shown.get(),
        || crate::kit::missing_renderer(|| false),
    )
    .into_element()
}

#[cfg(feature = "mixed-screens")]
fn mixed_controls_with_policy(
    surface: usize,
    embedded: bool,
    render: Option<PipControlsRenderer>,
    bind: impl Fn(PipControlsModel) -> Memo<PipControlsFrame> + Copy + 'static,
    store: PipStore,
    shown: Signal<bool>,
    touch: TouchHook,
) -> AnyElement {
    let model = PipControlsModel {
        store,
        shown,
        touch,
    };
    let fallback = move || {
        #[cfg(all(patina_embedded_ui, not(test)))]
        {
            let _ = embedded;
            embedded_fallback(shown)
        }
        #[cfg(any(test, not(patina_embedded_ui)))]
        if embedded {
            embedded_fallback(shown)
        } else {
            native::chrome(store, shown, touch).into_element()
        }
    };
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(match render {
            None => fallback(),
            Some(render) => when(
                move || render.get().is_some(),
                move || mount_mixed(surface, render, bind, model),
            )
            .otherwise(fallback)
            .into_element(),
        })
        .into_element()
}

#[cfg(feature = "mixed-screens")]
fn mixed_controls(
    surface: usize,
    render: Option<PipControlsRenderer>,
    bind: impl Fn(PipControlsModel) -> Memo<PipControlsFrame> + Copy + 'static,
    store: PipStore,
    shown: Signal<bool>,
    touch: TouchHook,
) -> AnyElement {
    mixed_controls_with_policy(
        surface,
        cfg!(patina_embedded_ui),
        render,
        bind,
        store,
        shown,
        touch,
    )
}

#[cfg(test)]
mod tests {
    use super::size_for;

    #[test]
    fn it_opens_600_wide_in_the_shape_of_the_stream() {
        assert_eq!(size_for(None), (600.0, 338.0), "16:9 until known");
        assert_eq!(size_for(Some((1920, 1080))), (600.0, 338.0));
        assert_eq!(
            size_for(Some((720, 576))),
            (600.0, 450.0),
            "5:4 → 4:3 at most"
        );
        assert_eq!(size_for(Some((640, 480))), (600.0, 450.0));
        assert_eq!(
            size_for(Some((3840, 1080))),
            (600.0, 257.0),
            "21:9 at least"
        );
        assert_eq!(size_for(Some((0, 0))), (600.0, 338.0), "no size yet");
    }

    #[cfg(all(feature = "mixed-screens", feature = "test-support"))]
    fn test_pip_store() -> crate::stores::pip::PipStore {
        use crate::stores::pip::{PipHooks, PipStore};
        use std::rc::Rc;

        let store = PipStore::new(
            true,
            PipHooks {
                now_ms: Rc::new(|| 0),
                paused: Rc::new(|| false),
                video_size: Rc::new(|| Some((1920, 1080))),
                playback_identity: Rc::new(|| Some((1, 1))),
                listen_choice: Rc::new(|| true),
                listen_heard: Rc::new(|| false),
                listen_sounding: Rc::new(|| false),
                listen_select: Rc::new(|| {}),
                toggle_paused: Rc::new(|| {}),
                zappable: Rc::new(|| true),
                zap: Rc::new(|_| {}),
                exit_back_to_app: Rc::new(|| {}),
                exit_close: Rc::new(|| {}),
            },
        );
        store.configure_desktop();
        store.apply_report(true, false, true);
        store
    }

    #[cfg(all(feature = "mixed-screens", feature = "test-support"))]
    #[test]
    fn mixed_controls_falls_back_natively_without_renderer_and_avoids_duplicate_native_chrome() {
        use super::{PipControlsFrame, mixed_controls};
        use crate::kit::facts::TouchHook;
        use nsh_core::prelude::*;

        fn make_probe(render: Option<super::PipControlsRenderer>) -> impl IntoElement {
            let store = test_pip_store();
            let shown = signal(true);
            let touch = TouchHook::new(|| {});
            view().w(px(600.0)).h(px(338.0)).child(mixed_controls(
                0,
                render,
                |model| crate::wiring::navigation::bind_pip_controls(0, model),
                store,
                shown,
                touch,
            ))
        }

        #[component]
        fn AbsentPropProbe() -> impl IntoElement {
            make_probe(None)
        }

        #[component]
        fn OmittedRendererProbe() -> impl IntoElement {
            make_probe(Some(Prop::new(None)))
        }

        #[component]
        fn MountedRendererProbe() -> impl IntoElement {
            let renderer = Renderer::new(|frame: &PipControlsFrame| {
                let badge_id = frame.sound_badge_id.clone();
                let open = frame.open;
                view()
                    .test_id("tsx-pip-controls")
                    .absolute()
                    .inset_0()
                    .child(
                        (!badge_id.is_empty())
                            .then(|| view().test_id(&badge_id).w(px(24.0)).h(px(24.0))),
                    )
                    .child(open.then(|| view().test_id("pip-back").w(px(32.0)).h(px(32.0))))
            });
            make_probe(Some(Prop::new(Some(renderer))))
        }

        for (name, root) in [
            (
                "absent prop",
                nsh_core::element::Root::of::<AbsentPropProbe>(),
            ),
            (
                "omitted renderer",
                nsh_core::element::Root::of::<OmittedRendererProbe>(),
            ),
        ] {
            let mut app = crate::test_support::headless::Headless::start_controlled(
                nsh_engine::EngineConfig::new(root),
            )
            .unwrap();
            app.wait_for("id:pip-muted").unwrap();
            app.wait_for("id:pip-back").unwrap();
            assert!(
                !app.screen().matches("id:tsx-pip-controls").unwrap(),
                "{name} must keep native fallback"
            );
            assert_eq!(app.screen().count("id:pip-muted").unwrap(), 1);
            assert_eq!(app.screen().count("id:pip-back").unwrap(), 1);
        }

        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<MountedRendererProbe>()),
        )
        .unwrap();
        app.wait_for("id:tsx-pip-controls >> id:pip-muted").unwrap();
        app.wait_for("id:tsx-pip-controls >> id:pip-back").unwrap();
        assert_eq!(
            app.screen().count("id:pip-muted").unwrap(),
            1,
            "mounted TSX renderer must not duplicate the native sound badge"
        );
        assert_eq!(
            app.screen().count("id:pip-back").unwrap(),
            1,
            "mounted TSX renderer must not duplicate native hover controls"
        );
    }

    #[cfg(all(feature = "mixed-screens", feature = "test-support"))]
    #[test]
    fn embedded_pip_fallback_respects_controls_lifetime_and_keeps_native_controls_intact() {
        use super::{PipControlsFrame, mixed_controls_with_policy};
        use crate::kit::facts::TouchHook;
        use nsh_core::prelude::*;
        use std::time::Duration;

        const GONE: Duration = Duration::from_secs(2);

        fn stub_renderer() -> Renderer<PipControlsFrame> {
            Renderer::new(|frame: &PipControlsFrame| {
                let open = frame.open;
                view()
                    .test_id("tsx-pip-controls")
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::BoxNone)
                    .child(open.then(|| view().test_id("pip-back").w(px(32.0)).h(px(32.0))))
            })
        }

        #[component]
        fn Probe() -> impl IntoElement {
            let store = test_pip_store();
            let shown = signal(false);
            let clicks = signal(0u32);
            let render_sig = signal(Some(stub_renderer()));
            let touch = TouchHook::new(|| {});

            view()
                .w(px(640.0))
                .h(px(420.0))
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .gap(px(4.0))
                        .child(
                            text("show")
                                .test_id("btn-show")
                                .on_press(move || shown.set(true)),
                        )
                        .child(
                            text("hide")
                                .test_id("btn-hide")
                                .on_press(move || shown.set(false)),
                        )
                        .child(
                            text("drop")
                                .test_id("btn-drop")
                                .on_press(move || render_sig.set(None)),
                        )
                        .child(
                            text("restore")
                                .test_id("btn-restore")
                                .on_press(move || render_sig.set(Some(stub_renderer()))),
                        )
                        .child(text(move || format!("clicks={}", clicks.get())).test_id("clicks")),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .child(
                            view()
                                .flex_1()
                                .test_id("emb-live")
                                .child(
                                    view()
                                        .test_id("pip-video")
                                        .absolute()
                                        .inset_0()
                                        .on_press(move || clicks.set(clicks.get_untracked() + 1)),
                                )
                                .child(mixed_controls_with_policy(
                                    0,
                                    true,
                                    Some(Prop::from(render_sig)),
                                    |m| crate::wiring::navigation::bind_pip_controls(0, m),
                                    store,
                                    shown,
                                    touch,
                                )),
                        )
                        .child(view().flex_1().test_id("emb-none").child(
                            mixed_controls_with_policy(
                                1,
                                true,
                                None,
                                |m| crate::wiring::navigation::bind_pip_controls(1, m),
                                store,
                                shown,
                                touch,
                            ),
                        ))
                        .child(view().flex_1().test_id("native-ctl").child(
                            mixed_controls_with_policy(
                                2,
                                false,
                                None,
                                |m| crate::wiring::navigation::bind_pip_controls(2, m),
                                store,
                                shown,
                                touch,
                            ),
                        )),
                )
        }

        let mut app =
            crate::test_support::headless::Headless::start_controlled(nsh_engine::EngineConfig {
                viewport: Size::new(px(800.0), px(600.0)),
                ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>())
            })
            .unwrap();

        // While controls are hidden (shown == false), neither absent prop nor runtime drop
        // may mount the opaque fallback over video; pip-video remains interactive.
        app.wait_for("id:emb-live >> id:tsx-pip-controls").unwrap();
        assert!(
            !app.screen()
                .matches("id:emb-none >> id:renderer-unavailable")
                .unwrap()
        );
        app.press("id:btn-drop").unwrap();
        app.wait_for_gone("id:emb-live >> id:tsx-pip-controls", GONE)
            .unwrap();
        assert!(
            !app.screen()
                .matches("id:emb-live >> id:renderer-unavailable")
                .unwrap()
        );
        assert!(
            !app.screen()
                .matches("id:emb-none >> id:renderer-unavailable")
                .unwrap()
        );
        app.press("id:emb-live >> id:pip-video").unwrap();
        app.wait_for("text:clicks=1").unwrap();

        // Native controls stay intact: badge visible, hover controls hidden until shown.
        app.wait_for("id:native-ctl >> id:pip-muted").unwrap();
        assert!(
            !app.screen()
                .matches("id:native-ctl >> id:pip-back")
                .unwrap()
        );
        assert!(
            !app.screen()
                .matches("id:native-ctl >> id:renderer-unavailable")
                .unwrap()
        );

        // Hover enter (shown == true): embedded fallback shows alert, native shows controls.
        app.press("id:btn-show").unwrap();
        app.wait_for("id:emb-live >> id:renderer-unavailable")
            .unwrap();
        app.wait_for("id:emb-none >> id:renderer-unavailable")
            .unwrap();
        app.wait_for("id:native-ctl >> id:pip-back").unwrap();
        assert_eq!(
            app.screen()
                .accessibility(Some("id:emb-live >> id:renderer-unavailable"))
                .unwrap()
                .and_then(|node| node.role),
            Some(AccessibilityRole::Alert),
        );

        // Hover leave (shown == false): alert and native controls both dismiss, video clickable again.
        app.press("id:btn-hide").unwrap();
        app.wait_for_gone("id:emb-live >> id:renderer-unavailable", GONE)
            .unwrap();
        app.wait_for_gone("id:emb-none >> id:renderer-unavailable", GONE)
            .unwrap();
        app.wait_for_gone("id:native-ctl >> id:pip-back", GONE)
            .unwrap();
        app.press("id:emb-live >> id:pip-video").unwrap();
        app.wait_for("text:clicks=2").unwrap();

        // Restoring the renderer recovers TSX controls on hover without showing the alert.
        app.press("id:btn-restore").unwrap();
        app.press("id:btn-show").unwrap();
        app.wait_for("id:emb-live >> id:tsx-pip-controls >> id:pip-back")
            .unwrap();
        assert!(
            !app.screen()
                .matches("id:emb-live >> id:renderer-unavailable")
                .unwrap()
        );
    }
}
