//! The desktop's window and mouse around the player: window full screen
//! (F11 on Linux and Ctrl+Cmd+F on macOS are the platform's own
//! shortcuts; the panels' button, a double click on the video and Escape
//! are ours) and mouse movement over full-screen video, which shows the
//! player panels. Off desktops the window has no state, so these read "not
//! full screen" and do nothing.

use crate::kit::i18n::tr;
use nsh_core::prelude::{effect, px, timer, untracked};

use std::cell::{Cell, RefCell};

use nsh_core::desktop::{MenuRole, WindowMode};
use nsh_core::element::desktop::{MenuItem, WindowRef, current_window, set_application_menu};

mod display_bounds;
pub(crate) mod quit_confirm;
pub(crate) mod quit_confirm_view;
/// The desktop backends, where the app owns the window and the sound:
/// Linux, macOS and Windows.
pub const DESKTOP: bool = crate::host::DESKTOP;

thread_local! {
    static WINDOW: RefCell<Option<WindowRef>> = const { RefCell::new(None) };
    /// Where the mouse last was (window points).
    static POINTER: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
    /// Stop and quit is closing the recordings (`stop_recordings_and_quit`):
    /// a close or Quit meanwhile neither asks again nor starts it twice.
    static QUITTING: Cell<bool> = const { Cell::new(false) };
    /// Closing the main window hid it (#475): set by its hiding, cleared
    /// once it shows again. A minimized window, or one macOS's Hide hid
    /// (Cmd+H), is not hidden by closing.
    static HIDDEN_BY_CLOSE: Cell<bool> = const { Cell::new(false) };
}

/// Whether closing the main window during a capture keeps recording with
/// the window hidden (macOS, with its Dock icon) rather than asking
/// whether to stop recording and quit (Windows, Linux). The headless
/// scenarios keep the macOS behavior on every desktop unless
/// `IPTV_TEST_CLOSE_ASKS` is set, which asks on every desktop
/// (`desktop_workflows.rs`).
fn close_keeps_recording() -> bool {
    if cfg!(feature = "test-support") {
        return std::env::var_os("IPTV_TEST_CLOSE_ASKS").is_none();
    }
    crate::host::MACOS
}

/// Keeps the app's window; call while the app renders.
pub fn bind(ui: nsh_core::prelude::Owner) {
    let window = current_window();
    WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
    if !DESKTOP {
        return;
    }
    let mut attributes = nsh_core::desktop::WindowAttributes::default();
    attributes.close_on_press = Some(false);
    window.set(attributes);
    // Hides the main window with nothing playing in it (`docs/interaction.md`,
    // "Closing"): no stream plays or holds a connection out of sight. The
    // viewer's Stop, not only the stream's: nothing counts as playing, so
    // choosing the same channel after it shows again plays it. Player
    // windows are left as they are.
    let hide_main = move |window: &WindowRef| {
        if let Some(store) = ui.run(crate::stores::window::WindowSet::lookup).parental() {
            store.hidden();
        }
        crate::playback::pip::exit(ui, iptv_presentation::pip_window::Exit::Close);
        crate::playback::player_keys::stop_playback(ui);
        // Nothing autoplays in the hidden window, nor on showing again.
        crate::playback::browse_playback::hold(ui);
        HIDDEN_BY_CLOSE.with(|hidden| hidden.set(true));
        window.hide();
    };
    // The main window closed as Patina's last window (no player window is
    // open): Patina quits. During a capture Windows and Linux ask first, so
    // no recorder runs without a window (#275); macOS keeps recording with
    // its Dock icon, the window hidden, and asks on Quit.
    let close_last = move |window: &WindowRef| {
        let recording = crate::wiring::runtime_owner::runtime().recording_background_needed();
        if recording && !close_keeps_recording() {
            quit_confirm::open(ui);
        } else if recording {
            hide_main(window);
        } else {
            quit(ui);
        }
    };
    // The last player window closed while closing hid the main window:
    // that was Patina's last window, closing as the main window's own
    // close does (#475).
    let windows_open = std::cell::Cell::new(false);
    let last_window = window.clone();
    effect(move || {
        let open = crate::playback::player_windows::any_open(ui);
        if windows_open.replace(open) && !open {
            untracked(|| {
                if !QUITTING.with(Cell::get) && main_hidden() {
                    close_last(&last_window);
                }
            });
        }
    });
    // Shown again by the system or `on_reopen`: no longer hidden by closing.
    let shown_window = window.clone();
    let was_visible = std::cell::Cell::new(false);
    effect(move || {
        let visible = shown_window.state().is_some_and(|state| state.visible);
        let prev = was_visible.replace(visible);
        if visible && !prev {
            HIDDEN_BY_CLOSE.with(|hidden| hidden.set(false));
        }
    });
    let close_window = window.clone();
    window.on_close_press(move |reason| {
        if QUITTING.with(Cell::get) {
            return;
        }
        // The compact window closed by the viewer (Super+W, Alt+F4) does
        // what its ✕ does: playback stops and the window comes back on its
        // guide. Patina goes on. The system ending the session still quits.
        if reason != nsh_core::desktop::CloseReason::System
            && crate::playback::pip::exit(ui, iptv_presentation::pip_window::Exit::Close)
        {
            return;
        }
        if reason == nsh_core::desktop::CloseReason::System {
            quit(ui);
            return;
        }
        // Closing a window affects that window only (#475): while player
        // windows are open the main window hides, its own playback stopped,
        // and they play on. Patina goes on until the last window closes
        // (the effect above).
        if untracked(|| crate::playback::player_windows::any_open(ui)) {
            hide_main(&close_window);
            return;
        }
        close_last(&close_window);
    });
    keep_reachable(window.clone());
    // Reopening from the macOS Dock or a second launch brings the hidden or
    // minimized main window back.
    nsh_core::element::desktop::on_reopen(show_main);
    // Quit (the menu's, the platform's key) asks first during a capture.
    nsh_core::element::desktop::on_quit_request(move || {
        if QUITTING.with(Cell::get) {
            return;
        }
        if crate::wiring::runtime_owner::runtime().recording_background_needed() {
            // The question shows in the main window: out of compact first.
            crate::playback::pip::exit(ui, iptv_presentation::pip_window::Exit::BackToApp);
            quit_confirm::open(ui);
        } else {
            quit(ui);
        }
    });
}

/// Whether closing hid the main window, and it has not shown since. Not
/// when it is only minimized or hidden with the app (macOS's Hide).
pub(crate) fn main_hidden() -> bool {
    HIDDEN_BY_CLOSE.with(Cell::get)
}

/// Shows the main window, in front, also when closing hid or minimized it.
pub(crate) fn show_main() {
    HIDDEN_BY_CLOSE.with(|hidden| hidden.set(false));
    with_window(|window| {
        if window.state().is_some_and(|state| state.minimized) {
            window.restore();
        }
        window.show();
        window.focus();
    });
}

/// Stop and quit (`quit_confirm`): ends each running capture as the
/// viewer's Stop does, keeping what was recorded, waits briefly for them
/// to close their files, then quits.
pub(crate) fn stop_recordings_and_quit(ui: nsh_core::prelude::Owner) {
    if QUITTING.with(|quitting| quitting.replace(true)) {
        return;
    }
    let owner = crate::wiring::runtime_owner::runtime();
    crate::wiring::tasks::spawn_in_app(async move {
        // Every job still to record: with scheduling retired (#273), each
        // is a Record now, running or waiting for a connection.
        let running: Vec<_> = owner
            .recording_snapshot()
            .into_iter()
            .filter(|job| job.status.active())
            .map(|job| job.id)
            .collect();
        for id in running {
            if owner.stop_recording(id).await.is_err() {
                log::warn!("iptv recordings: a recording did not stop before quitting");
            }
        }
        // A stopped capture finishes its file before the recorder shuts
        // down, or it would be kept to resume at the next start.
        for _ in 0..50 {
            if !owner.recording_background_needed() {
                break;
            }
            timer(std::time::Duration::from_millis(200)).await;
        }
        quit(ui);
        // Still here (the recorder had not closed): the viewer may try again.
        QUITTING.with(|quitting| quitting.set(false));
    });
}

/// Whether the host reports and honors window positions: macOS and
/// Windows. GTK 4 tells no position on Linux (X11 or Wayland), where the
/// window manager or compositor keeps windows on the displays there are.
const POSITIONS: bool = crate::host::MACOS || crate::host::WINDOWS;

/// Keeps `window` reachable when displays go away or are arranged again,
/// when it first reports its state (a saved place restored onto a display
/// no longer there), and when it comes back from minimized or full screen:
/// it moves onto the nearest remaining display by
/// [`display_bounds::reachable`]. The viewer's own moves and
/// resizes do not run it, and a window the viewer can still grab is never
/// moved. Presentation only: nothing plays or stops.
pub(crate) fn keep_reachable(window: WindowRef) {
    if !POSITIONS {
        return;
    }
    // Changes when the window first reports its state and when it enters
    // or leaves a plain on-screen window; not when it is dragged.
    let settled = {
        let window = window.clone();
        nsh_core::prelude::computed(move || window.state().map(|s| on_screen(&s)))
    };
    effect(move || {
        let displays = nsh_core::element::desktop::displays();
        if settled.get() != Some(true) {
            return;
        }
        untracked(|| {
            let Some(frame) = window.state().and_then(|s| recovery(&s, &displays)) else {
                return;
            };
            log::info!(
                "iptv window {}: back onto a display at {:?},{:?}",
                window.id(),
                frame.x,
                frame.y
            );
            window.set_bounds(frame);
        });
    });
}

/// A plain window on the screen: the only kind Patina moves.
fn on_screen(state: &nsh_core::desktop::WindowState) -> bool {
    state.mode == WindowMode::Normal && !state.minimized
}

/// Where a window in `state` must go to be reachable on `displays`, if
/// anywhere ([`keep_reachable`]).
fn recovery(
    state: &nsh_core::desktop::WindowState,
    displays: &[nsh_core::desktop::Display],
) -> Option<nsh_core::desktop::WindowFrame> {
    if !on_screen(state) {
        return None;
    }
    let rect = |b: nsh_core::Bounds<nsh_core::Points>| {
        (b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0)
    };
    let areas: Vec<_> = displays.iter().map(|d| rect(d.visible_bounds)).collect();
    let (x, y, w, h) = display_bounds::reachable(rect(state.bounds), &areas)?;
    Some(nsh_core::desktop::WindowFrame {
        x: Some(px(x)),
        y: Some(px(y)),
        width: Some(px(w)),
        height: Some(px(h)),
        ..Default::default()
    })
}

/// Runs `f` on the app's window; `None` off desktops.
pub(crate) fn with_window<T>(f: impl FnOnce(&WindowRef) -> T) -> Option<T> {
    WINDOW.with(|w| w.borrow().as_ref().map(f))
}

/// Brings the app's window to the front, focused.
pub fn focus_main() {
    with_window(WindowRef::focus);
}

/// Whether the window is in full screen (reading subscribes).
pub fn fullscreen() -> bool {
    WINDOW.with(|w| {
        w.borrow()
            .as_ref()
            .and_then(WindowRef::state)
            .is_some_and(|s| s.mode == WindowMode::FullScreen)
    })
}

/// macOS's menu bar: the app menu (About, Settings…, Hide, Quit), File
/// (New window, from the window the viewer is in), Edit (text fields' cut,
/// copy and paste go through it), View (window full screen) and Window. Elsewhere none: GTK would draw a menu bar in the
pub(crate) fn application_menu_items(
    new_window_enabled: bool,
    on_settings: impl Fn() + 'static,
    on_new_window: impl Fn() + 'static,
) -> Vec<MenuItem> {
    let role = MenuItem::role;
    vec![
        // The app menu (AppKit titles it with the app's name).
        MenuItem::submenu(
            "Patina",
            [
                role(MenuRole::About),
                MenuItem::separator(),
                MenuItem::new(tr("Settings…"))
                    .shortcut("mod+,")
                    .on_select(on_settings),
                MenuItem::separator(),
                role(MenuRole::Hide),
                role(MenuRole::HideOthers),
                role(MenuRole::ShowAll),
                MenuItem::separator(),
                role(MenuRole::Quit),
            ],
        ),
        // New window, as every macOS app's File menu (`player_windows.rs`).
        MenuItem::submenu(
            tr("File"),
            [MenuItem::new(tr("New window"))
                .shortcut("mod+n")
                .disabled(!new_window_enabled)
                .on_select(on_new_window)],
        ),
        MenuItem::submenu(
            tr("Edit"),
            [
                role(MenuRole::Undo),
                role(MenuRole::Redo),
                MenuItem::separator(),
                role(MenuRole::Cut),
                role(MenuRole::Copy),
                role(MenuRole::Paste),
                role(MenuRole::SelectAll),
            ],
        ),
        // Ctrl+Cmd+F, as every macOS app.
        MenuItem::submenu(tr("View"), [role(MenuRole::ToggleFullScreen)]),
        MenuItem::submenu(
            tr("Window"),
            [
                role(MenuRole::Minimize),
                role(MenuRole::Zoom),
                MenuItem::separator(),
                role(MenuRole::Close),
            ],
        ),
    ]
}

/// window. Call while the app renders.
pub fn menus(ui: nsh_core::prelude::Owner) {
    if !crate::host::MACOS {
        return;
    }
    // Read apart, so the menu is not rebuilt on every change of the player
    // windows (a volume step) or of multiview (a focus move).
    let new_window =
        nsh_core::prelude::computed(move || crate::playback::player_windows::can_open_window(ui));
    effect(move || {
        set_application_menu(application_menu_items(
            new_window.get(),
            move || crate::root::settings_screen::open(ui),
            move || crate::playback::player_windows::open_window_from_focused(ui),
        ));
    });
}

pub fn set_fullscreen(on: bool) {
    WINDOW.with(|w| {
        if let Some(w) = w.borrow().as_ref() {
            log::info!("iptv window: full screen {on}");
            w.set_mode(if on {
                WindowMode::FullScreen
            } else {
                WindowMode::Normal
            });
        }
    });
}

pub fn toggle_fullscreen() {
    set_fullscreen(!untracked(fullscreen));
}

/// The mouse is at (`x`, `y`) at `now_ms`: whether it moved, at most every
/// [`POINTER_EVERY_MS`] (moves come once per frame; a redraw under a
/// resting mouse reports the same place again and must not keep the panels
/// up).
pub fn pointer_moved(x: f32, y: f32, now_ms: u64) -> bool {
    let moved = POINTER.with(|p| {
        let moved = p
            .get()
            .is_none_or(|(px, py)| (px - x).abs() + (py - y).abs() >= 2.0);
        if moved {
            p.set(Some((x, y)));
        }
        moved
    });
    moved
        && LAST_MOVE.with(|last| {
            let due = last
                .get()
                .is_none_or(|at| now_ms.saturating_sub(at) >= POINTER_EVERY_MS);
            if due {
                last.set(Some(now_ms));
            }
            due
        })
}

/// The mouse is at (`x`, `y`) in window `window` (its player surface: 0 is
/// the main window): whether it traveled at least [`TRAVEL`] points from
/// where it rested. Movement accumulates from that anchor, so a slow mouse
/// counts too; the anchor moves only once the threshold is crossed. The
/// first report in a window only records the place, so a resting mouse that
/// a window reports when it opens or redraws never counts. Each window keeps
/// its own anchor: their coordinates are their own.
pub fn pointer_traveled(window: usize, x: f32, y: f32) -> bool {
    TRAVELED.with(|anchors| {
        let mut anchors = anchors.borrow_mut();
        if anchors.len() <= window {
            anchors.resize(window + 1, None);
        }
        let traveled =
            anchors[window].is_some_and(|(ax, ay)| (ax - x).abs() + (ay - y).abs() >= TRAVEL);
        if traveled || anchors[window].is_none() {
            anchors[window] = Some((x, y));
        }
        traveled
    })
}

/// The mouse entered window `window` at (`x`, `y`): where it rests there
/// now, so entering is no travel.
pub fn pointer_entered(window: usize, x: f32, y: f32) {
    TRAVELED.with(|anchors| {
        let mut anchors = anchors.borrow_mut();
        if anchors.len() <= window {
            anchors.resize(window + 1, None);
        }
        anchors[window] = Some((x, y));
    });
}

/// Window `window` closed: a later window on its surface starts afresh.
pub fn pointer_forget(window: usize) {
    TRAVELED.with(|anchors| {
        if let Some(anchor) = anchors.borrow_mut().get_mut(window) {
            *anchor = None;
        }
    });
}

/// How far the mouse must move to count as the viewer using it.
const TRAVEL: f32 = 4.0;

thread_local! {
    static TRAVELED: RefCell<Vec<Option<(f32, f32)>>> = const { RefCell::new(Vec::new()) };
}

/// How often mouse movement restarts the panels' timer at most.
const POINTER_EVERY_MS: u64 = 250;

thread_local! {
    static LAST_MOVE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Explicit quit preserves future recording intent but stops the native host.
pub(crate) fn quit(owner: nsh_core::prelude::Owner) {
    if crate::wiring::runtime_owner::runtime().shutdown_recording_host() {
        close_after_shutdown(owner);
    } else {
        crate::kit::toast::notify(tr(
            "The recording host is still closing; try quitting again",
        ));
    }
}

pub(crate) fn close_after_shutdown(owner: nsh_core::prelude::Owner) {
    crate::playback::player::watch_time::flush(owner);
    crate::host::diagnostics::flush();
    with_window(WindowRef::close);
    // The window may be hidden (macOS), and closing it alone would
    // leave the app running: quit the app too.
    nsh_core::element::desktop::quit();
}

#[cfg(test)]
mod tests {
    use super::recovery;
    use nsh_core::desktop::{Display, DisplayId, WindowMode, WindowPlacement, WindowState};
    use nsh_core::geometry::{Bounds, point, px, size};

    fn state(x: f32, y: f32, mode: WindowMode, minimized: bool) -> WindowState {
        let bounds = Bounds::new(point(px(x), px(y)), size(px(960.0), px(540.0)));
        let mut state = WindowState::new(bounds, WindowPlacement::new(mode, bounds));
        state.mode = mode;
        state.minimized = minimized;
        state
    }

    fn display(x: f32, y: f32, w: f32, h: f32) -> Display {
        let area = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        Display::new(DisplayId(1), area, area, true)
    }

    #[test]
    fn slow_movement_accumulates_per_window_and_entering_is_no_travel() {
        use super::{pointer_entered, pointer_forget, pointer_traveled};
        // The first report only rests the anchor; the same place is no move.
        assert!(!pointer_traveled(0, 100.0, 100.0));
        assert!(!pointer_traveled(0, 100.0, 100.0));
        // One point at a time still adds up to the threshold.
        assert!(!pointer_traveled(0, 101.0, 100.0));
        assert!(!pointer_traveled(0, 102.0, 100.0));
        assert!(!pointer_traveled(0, 103.0, 100.0));
        assert!(pointer_traveled(0, 104.0, 100.0));
        // The anchor moved there.
        assert!(!pointer_traveled(0, 105.0, 100.0));
        // Another window's coordinates are its own: no jump between them.
        assert!(!pointer_traveled(1, 900.0, 600.0));
        assert!(!pointer_traveled(0, 103.0, 101.0));
        // Entering a window rests the anchor where the mouse came in.
        pointer_entered(1, 10.0, 10.0);
        assert!(!pointer_traveled(1, 11.0, 10.0));
        // A new window on a closed one's surface starts afresh.
        pointer_forget(1);
        assert!(!pointer_traveled(1, 500.0, 500.0));
        assert!(pointer_traveled(1, 510.0, 500.0));
    }

    #[test]
    fn only_a_plain_window_off_every_display_moves() {
        let primary = [display(0.0, 0.0, 1920.0, 1040.0)];
        // Left on a display that went away: back onto the primary.
        let frame = recovery(&state(-1400.0, -150.0, WindowMode::Normal, false), &primary)
            .expect("moved back");
        assert_eq!((frame.x, frame.y), (Some(px(0.0)), Some(px(0.0))));
        assert_eq!(
            (frame.width, frame.height),
            (Some(px(960.0)), Some(px(540.0)))
        );
        // Still grabbable: left where the viewer put it.
        assert!(recovery(&state(100.0, 80.0, WindowMode::Normal, false), &primary).is_none());
        // Minimized or full screen: the host places it; checked again when
        // it comes back (`keep_reachable` tracks that change).
        assert!(recovery(&state(-1400.0, 0.0, WindowMode::Normal, true), &primary).is_none());
        assert!(
            recovery(
                &state(-1400.0, 0.0, WindowMode::FullScreen, false),
                &primary
            )
            .is_none()
        );
        // No display reported: never moved.
        assert!(recovery(&state(-1400.0, 0.0, WindowMode::Normal, false), &[]).is_none());
    }
}
