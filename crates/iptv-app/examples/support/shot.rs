//! Saves a picture of a preview's window once it has stopped drawing, then
//! ends the process.
//!
//! The picture is rendered offscreen from the window's own content, the way
//! NSH's Linux test agent takes its screenshots, so the window has to be
//! mapped but not seen: `tools/ui-shot.py` runs previews on a hidden display.

use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use nsh_platform_linux::gtk4::{self as gtk, gio, glib, graphene, prelude::*};

/// Set once the picture is written; read by [`failed`].
static SAVED: AtomicBool = AtomicBool::new(false);

/// How often the main loop looks at the window.
const POLL: Duration = Duration::from_millis(50);
/// The window has settled when it painted and then stayed still this long.
const QUIET: Duration = Duration::from_millis(400);
/// A window that keeps drawing (a spinner, a caret) is saved as it is after this long.
const LIMIT: Duration = Duration::from_secs(15);

/// Saves the first shown window as a PNG at `path` once it settles, then
/// quits the app. The window has settled when `ready` holds (the page's
/// fonts have arrived, say: text is laid out again with them) and it has
/// since stayed still. Call it before the platform's `run_app`, which it
/// runs on and which returns once the picture is taken; [`failed`] then says
/// whether the file was written.
pub fn when_settled(path: PathBuf, ready: impl Fn() -> bool + 'static) {
    let started = Instant::now();
    let painted = Rc::new(Cell::new(None::<Instant>));
    let hooked = Cell::new(false);
    let ready_since = Cell::new(None::<Instant>);
    glib::timeout_add_local(POLL, move || {
        let late = started.elapsed() > LIMIT;
        let Some(window) = shown_window() else {
            if late {
                eprintln!("ui shot: no window opened within {LIMIT:?}");
                for widget in gtk::Window::list_toplevels() {
                    eprintln!(
                        "  toplevel {}: visible {}, mapped {}, {}x{}",
                        widget.type_().name(),
                        widget.is_visible(),
                        widget.is_mapped(),
                        widget.width(),
                        widget.height()
                    );
                }
                return finish(false);
            }
            return glib::ControlFlow::Continue;
        };
        if !hooked.get() {
            // A window just mapped may have no frame clock yet: ask again.
            if let Some(clock) = window.frame_clock() {
                hooked.set(true);
                let painted = Rc::clone(&painted);
                clock.connect_after_paint(move |_| painted.set(Some(Instant::now())));
                window.queue_draw();
                return glib::ControlFlow::Continue;
            }
        }
        if ready_since.get().is_none() && ready() {
            ready_since.set(Some(Instant::now()));
        }
        // Still since it became ready too: what `ready` waited for is drawn
        // a frame or two after it holds.
        let still = |since: Option<Instant>| since.is_some_and(|at| at.elapsed() >= QUIET);
        let quiet = still(ready_since.get()) && still(painted.get());
        if !quiet && !late {
            return glib::ControlFlow::Continue;
        }
        if painted.get().is_none() {
            eprintln!("ui shot: the window never painted within {LIMIT:?}");
            return finish(false);
        }
        if ready_since.get().is_none() {
            eprintln!("ui shot: the page's fonts had not arrived after {LIMIT:?}");
            return finish(false);
        }
        if !quiet {
            eprintln!("ui shot: still drawing after {LIMIT:?}; saved what was shown");
        }
        let saved = shot(&window).and_then(|png| {
            std::fs::write(&path, png).map_err(|error| format!("{}: {error}", path.display()))
        });
        if let Err(error) = &saved {
            eprintln!("ui shot: {error}");
        }
        finish(saved.is_ok())
    });
}

/// Whether no picture was written: [`when_settled`] could not, or the app
/// ended before it did.
pub fn failed() -> bool {
    !SAVED.load(Ordering::Relaxed)
}

/// Records the result and ends the main loop the ordinary way: leaving the
/// process from inside it aborts in GTK's teardown.
fn finish(saved: bool) -> glib::ControlFlow {
    SAVED.store(saved, Ordering::Relaxed);
    match gio::Application::default() {
        Some(app) => app.quit(),
        None => std::process::exit(i32::from(!saved)),
    }
    glib::ControlFlow::Break
}

/// The app's window: the first toplevel that is mapped and has laid out
/// content. NSH's own host window is never shown.
fn shown_window() -> Option<gtk::Window> {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .find(|window| {
            window.is_mapped()
                && window
                    .child()
                    .is_some_and(|child| child.width() > 0 && child.height() > 0)
        })
}

/// The window's content as PNG bytes, at the window's scale.
fn shot(window: &gtk::Window) -> Result<Vec<u8>, String> {
    let child = window.child().ok_or("the window shows nothing")?;
    // A resize queued since the last frame leaves widgets without an
    // allocation, which GTK does not snapshot.
    window.allocate(window.width(), window.height(), -1, None);
    let scale = window.scale_factor().max(1) as f32;
    let (width, height) = (child.width() as f32 * scale, child.height() as f32 * scale);
    let snapshot = gtk::Snapshot::new();
    snapshot.scale(scale, scale);
    let origin = child
        .compute_point(window, &graphene::Point::zero())
        .unwrap_or_else(graphene::Point::zero);
    snapshot.translate(&graphene::Point::new(-origin.x(), -origin.y()));
    // Through the window and not a widget paintable: a window that got no
    // frame since its last change would otherwise come out empty.
    window.snapshot_child(&child, &snapshot);
    let bounds = graphene::Rect::new(0.0, 0.0, width, height);
    // An empty picture would pass for a page that drew nothing.
    let node = snapshot.to_node().ok_or("the window drew nothing")?;
    let renderer = window.renderer().ok_or("the window has no renderer")?;
    let texture = renderer.render_texture(&node, Some(&bounds));
    Ok(texture.save_to_png_bytes().to_vec())
}
