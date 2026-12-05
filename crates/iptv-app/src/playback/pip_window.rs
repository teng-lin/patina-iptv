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

use crate::kit::i18n::tr;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use iptv_player_mpv::pip_window::{TITLE, WIDTH};
use iptv_presentation::pip_window::{self as pw, Exit, Hover};
use nsh_core::desktop::{
    WindowAttributes, WindowFrame, WindowFrameStyle, WindowLevel, WindowMode, WindowPlacement,
    Workspaces,
};
use nsh_core::element::desktop::{WindowRef, display};
use nsh_core::prelude::*;

use crate::kit::ui_kit::icons::{self, Icon};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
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
    attributes.minimizable = Some(!compact);
    attributes.maximizable = Some(!compact);
    attributes.close_on_escape = Some(false);
    attributes.min_size = Some(if compact {
        Some(nsh_core::Size::new(px(COMPACT_MIN.0), px(COMPACT_MIN.1)))
    } else {
        normal_min
    });
    attributes
}

/// A window's compact presentation, applied once it is out of the
/// operating system's full screen: at once when it is not in it, else when
/// it has left it. macOS leaves full screen asynchronously, and a style or
/// frame set on the way is lost (AppKit restores the frame it had before).
#[derive(Clone, Default)]
pub(crate) struct Compacting(Rc<RefCell<Option<Pending>>>);

/// What waits for a window to leave the operating system's full screen.
enum Pending {
    /// Its compact presentation, at this frame.
    Enter(WindowAttributes, WindowFrame),
    /// Back as it was (left compact before that applied): its attributes,
    /// then its placement (full screen again, maximized or where it was).
    Leave(WindowAttributes, Option<WindowPlacement>),
}

impl Compacting {
    /// Applies what waits once `window` reports leaving full screen.
    pub(crate) fn watch(&self, window: &WindowRef) {
        let pending = self.clone();
        let target = window.clone();
        window.on_mode_change(move |mode, _| {
            if mode == WindowMode::FullScreen {
                return;
            }
            let waiting = pending.0.borrow_mut().take();
            match waiting {
                Some(Pending::Enter(attributes, frame)) => {
                    target.set(attributes);
                    target.set_bounds(frame);
                }
                Some(Pending::Leave(attributes, placement)) => {
                    target.set(attributes);
                    if let Some(placement) = placement {
                        target.set_placement(placement);
                    }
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
        if window
            .state()
            .is_some_and(|s| s.mode == WindowMode::FullScreen)
        {
            *self.0.borrow_mut() = Some(Pending::Enter(attributes, frame));
            window.set_mode(WindowMode::Normal);
            return;
        }
        window.set(attributes);
        window.set_mode(WindowMode::Normal);
        window.set_bounds(frame);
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
        let mut pending = self.0.borrow_mut();
        if pending.is_some() {
            *pending = Some(Pending::Leave(attributes, placement));
            return;
        }
        drop(pending);
        window.set(attributes);
        if let Some(placement) = placement {
            window.set_placement(placement);
        }
    }
}

/// The main window turns into the compact window while its player is in
/// picture in picture, and back where and as it was (maximized or full
/// screen too) when it leaves.
pub fn bind_main(ui: nsh_core::prelude::Owner) {
    if !crate::host::DESKTOP {
        return;
    }
    let saved = Cell::new(None);
    let was = Cell::new(false);
    let compacting = Compacting::default();
    crate::wiring::navigation::with_window(|window| compacting.watch(window));
    effect(move || {
        let compact = crate::playback::pip::in_window(ui);
        if was.replace(compact) == compact {
            return;
        }
        untracked(|| {
            let size = size_for(crate::root::player::player(ui).main().size.get());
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
            iptv_player_mpv::compact_main_window(compact);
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
pub(crate) fn chrome(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    // Escape in the main window while it is compact brings it back (a
    // player window binds its own, `player_windows.rs`). The key is this
    // binding's: no Back goes on to the window it restores
    // (`pip_control.rs` checks the video is still full screen).
    if crate::root::player::surface(ui) == 0 {
        on_key("escape", move |_| {
            crate::playback::pip::exit(ui, Exit::BackToApp);
        });
    }
    let hover = signal(Hover::default());
    let shown = signal(false);
    let drags = signal(true);
    let last = Cell::new(None::<(f32, f32)>);
    view()
        .absolute()
        .inset_0()
        .on_mouse_enter(move |_: &MouseEvent| pointer_moved(ui, hover, shown))
        .on_mouse_move(move |e: &MouseEvent| {
            let at = (e.page_position.x.0, e.page_position.y.0);
            // A redraw under a resting pointer reports it again.
            let moved = last
                .replace(Some(at))
                .is_none_or(|(x, y)| (x - at.0).abs() + (y - at.1).abs() >= 2.0);
            if moved {
                pointer_moved(ui, hover, shown);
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
                .on_press(move |e: &PressEvent| clicked(ui, hover, drags, e.clicks)),
        )
        .child(sound_badge(ui))
        .child(when(move || shown.get(), move || controls(ui)))
}

/// Whether this window is heard, while there is a choice: a speaker, or
/// a muted one. It takes no presses.
fn sound_badge(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    let badge = move |id: &'static str, name: fn() -> &'static str, icon: Icon| {
        view()
            .test_id(id)
            .label(name)
            .absolute()
            .left(px(8.0))
            .bottom(px(8.0))
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(12.0))
            .items_center()
            .justify_center()
            .bg(tint(0x000000, 0x99))
            .pointer_events(PointerEvents::None)
            .child(svg(icons::src(icon)).size(px(14.0)).text_color(rgb(WHITE)))
    };
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .child(when(
            move || crate::wiring::listen::choice(ui) && crate::wiring::listen::sounding(ui),
            move || badge("pip-heard", || tr("Sound on"), Icon::Volume),
        ))
        .child(when(
            move || crate::wiring::listen::choice(ui) && !crate::wiring::listen::sounding(ui),
            move || badge("pip-muted", || tr("Muted"), Icon::Muted),
        ))
}

/// The pointer moved over the window: the controls show, and hide after
/// a while without movement.
fn pointer_moved(ui: nsh_core::prelude::Owner, hover: Signal<Hover>, shown: Signal<bool>) {
    let now = crate::root::shared::now_ms(ui);
    hover.update(|h| h.moved(now));
    shown.set(true);
    // When they hide unless it moves again (`Hover::hide_at_ms`).
    let _task = set_timeout(Duration::from_millis(pw::HIDE_AFTER_MS), move || {
        let now = crate::root::shared::now_ms(ui);
        if untracked(|| hover.try_get()).is_some_and(|h| !h.shows(now)) {
            shown.try_set(false);
        }
    });
}

/// A click on the video: the second of a double click goes back to the
/// app; after the first, presses are clicks (not drags) for a moment.
fn clicked(ui: nsh_core::prelude::Owner, hover: Signal<Hover>, drags: Signal<bool>, clicks: u32) {
    crate::root::chrome::touched(ui);
    let now = crate::root::shared::now_ms(ui);
    let mut double = false;
    hover.update(|h| double = h.click(now));
    if double || clicks >= 2 {
        crate::playback::pip::exit(ui, Exit::BackToApp);
        return;
    }
    drags.set(false);
    // Once it can no longer become a double click
    // (`Hover::drags_again_at_ms`).
    let _task = set_timeout(Duration::from_millis(pw::DOUBLE_CLICK_MS + 1), move || {
        let now = crate::root::shared::now_ms(ui);
        if untracked(|| hover.try_get()).is_some_and(|h| h.drags(now)) {
            drags.try_set(true);
        }
    });
}

/// Back to the window at the top left, close at the top right, the previous
/// channel, play/pause and the next channel in the middle, Listen to this at
/// the bottom right.
fn controls(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    let paused = move || crate::root::player::paused(ui);
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .bg(tint(0x000000, 0x40))
        .child(
            button(
                "pip-back",
                || tr("Back to the app"),
                || Icon::BackToApp,
                32.0,
                move || {
                    crate::root::chrome::touched(ui);
                    crate::playback::pip::exit(ui, Exit::BackToApp);
                },
            )
            .absolute()
            .top(px(8.0))
            .left(px(8.0)),
        )
        .child(
            button(
                "pip-close",
                || tr("Close"),
                || Icon::Close,
                32.0,
                move || {
                    crate::root::chrome::touched(ui);
                    crate::playback::pip::exit(ui, Exit::Close);
                },
            )
            .absolute()
            .top(px(8.0))
            .right(px(8.0)),
        )
        .child(when(
            move || crate::wiring::listen::choice(ui) && !crate::wiring::listen::heard(ui),
            move || {
                button(
                    "pip-listen",
                    || tr("Listen to this"),
                    || Icon::Volume,
                    32.0,
                    move || crate::wiring::listen::listen(ui),
                )
                .absolute()
                .bottom(px(8.0))
                .right(px(8.0))
            },
        ))
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .flex_row()
                .gap(px(16.0))
                .pointer_events(PointerEvents::BoxNone)
                .child(button(
                    "pip-previous",
                    || tr("Previous channel"),
                    || Icon::ChannelPrevious,
                    32.0,
                    move || {
                        crate::root::chrome::touched(ui);
                        crate::playback::player_keys::zap(ui, -1);
                    },
                ))
                .child(button(
                    "pip-play",
                    move || {
                        if paused() { tr("Play") } else { tr("Pause") }
                    },
                    move || if paused() { Icon::Play } else { Icon::Pause },
                    48.0,
                    move || {
                        crate::root::chrome::touched(ui);
                        crate::root::player::command(
                            ui,
                            crate::root::player::PlayerCommand::TogglePaused,
                        );
                    },
                ))
                .child(button(
                    "pip-next",
                    || tr("Next channel"),
                    || Icon::ChannelNext,
                    32.0,
                    move || {
                        crate::root::chrome::touched(ui);
                        crate::playback::player_keys::zap(ui, 1);
                    },
                )),
        )
}

fn button(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    icon: impl Fn() -> Icon + 'static,
    size: f32,
    act: impl Fn() + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Button)
        .test_id(id)
        .w(px(size))
        .h(px(size))
        .rounded(px(size / 2.0))
        .items_center()
        .justify_center()
        .bg(tint(0x000000, 0x99))
        .hover(|s| s.bg(tint(0x303030, 0xE0)))
        .label(name)
        .on_press(move || {
            log::info!("iptv pip window: {id}");
            act();
        })
        .child(
            svg(move || icons::src(icon()))
                .size(px(size * 0.55))
                .text_color(rgb(WHITE)),
        )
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
}
