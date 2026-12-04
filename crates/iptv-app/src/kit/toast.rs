//! The app's persistent announcement and transient toast line.

use std::{cell::Cell, time::Duration};

use nsh_core::prelude::*;

use crate::{
    kit::scale::Scale,
    kit::ui_kit,
    theme::{LIST_TEXT, RADIUS},
    tint,
};

const NOTICE_FOR: Duration = Duration::from_millis(2_500);

thread_local! {
    /// Each window's notice line, by its player surface (0 is the main
    /// window's), made with the window under its owner.
    static NOTICES: std::cell::RefCell<Vec<Option<Notice>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The window the viewer used last (a key in it, or it took the focus):
    /// where a notice without a window of its own shows.
    static ACTIVE: Cell<usize> = const { Cell::new(0) };
}

fn register(surface: usize, notice: Option<Notice>) {
    NOTICES.with(|n| {
        let mut n = n.borrow_mut();
        if n.len() <= surface {
            n.resize(surface + 1, None);
        }
        n[surface] = notice;
    });
}

fn notice_of(surface: usize) -> Option<Notice> {
    NOTICES.with(|n| n.borrow().get(surface).copied().flatten())
}

/// The viewer is using the window on `surface` (a key in it, or it took the
/// focus): notices show there from now on.
pub(crate) fn set_active(surface: usize) {
    ACTIVE.with(|a| a.set(surface));
}

/// The window notices show in now (its player surface).
pub(crate) fn active() -> usize {
    ACTIVE.with(Cell::get)
}

/// A window's notice line: its text, how many notices it has shown, and the
/// layer's owner, which its timers run under.
#[derive(Clone, Copy)]
pub(crate) struct Notice {
    pub(crate) text: Signal<Option<String>>,
    shown: Signal<u64>,
    owner: Owner,
}

impl Notice {
    /// Made with the layer, under its owner.
    pub(crate) fn new() -> Self {
        Self {
            text: signal(None),
            shown: signal(0),
            owner: Owner::current(),
        }
    }
}

/// Where a notice line sits in its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Placement {
    /// Bottom-center, clearing the bottom and horizontal safe areas.
    Bottom,
    /// Bottom-center, lifted above a bottom bar whose height (including its
    /// own margin and bottom safe area) is the given value in points.
    BottomAbove(f32),
    /// Top-center, clearing the top and horizontal safe areas.
    Top,
}

/// The main window's notice line.
pub(crate) fn layer(placement: impl Fn() -> Placement + Copy + 'static) -> impl IntoElement {
    let state = Notice::new();
    register(0, Some(state));
    set_active(0);
    line_at("app-notice", move || state.text.get(), placement)
}

/// A player window's own notice line (the window on `surface`): what is
/// said about it, or done in it, shows there rather than in the main
/// window (#459).
pub(crate) fn window_layer(
    surface: usize,
    placement: impl Fn() -> Placement + Copy + 'static,
) -> impl IntoElement {
    let state = Notice::new();
    register(surface, Some(state));
    cleanup(move || {
        register(surface, None);
        if ACTIVE.with(Cell::get) == surface {
            set_active(0);
        }
    });
    line_at("window-notice", move || state.text.get(), placement)
}

pub(crate) fn line(
    id: &'static str,
    text: impl Fn() -> Option<String> + Copy + 'static,
) -> impl IntoElement {
    line_at(id, text, || Placement::Bottom)
}

fn line_at(
    id: &'static str,
    text: impl Fn() -> Option<String> + Copy + 'static,
    placement: impl Fn() -> Placement + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || text().is_some(),
        move || {
            let placement = computed(placement);
            view()
                .test_id(id)
                .role(AccessibilityRole::Alert)
                .absolute()
                .w_full()
                .left(px(0.0))
                .px_safe_area()
                .top(move || match placement.get() {
                    Placement::Top => Length::from(px(safe_area().top.0 + size.of(28.0))),
                    Placement::Bottom | Placement::BottomAbove(_) => Length::Auto,
                })
                .bottom(move || match placement.get() {
                    Placement::Top => Length::Auto,
                    Placement::Bottom => Length::from(px(safe_area().bottom.0 + size.of(28.0))),
                    Placement::BottomAbove(height) => Length::from(px(height + size.of(12.0))),
                })
                .items_center()
                .pointer_events(PointerEvents::None)
                .child(
                    view()
                        .w_full()
                        .px(move || size.px(16.0))
                        .items_center()
                        .pointer_events(PointerEvents::None)
                        .child(
                            ui_kit::body(size, move || text().unwrap_or_default())
                                .test_id("toast-bubble")
                                .max_w(percentage(1.0))
                                .px(move || size.px(18.0))
                                .py(move || size.px(12.0))
                                .rounded(px(RADIUS))
                                .text_color(rgb(LIST_TEXT))
                                .bg(tint(0x000000, 0xC0)),
                        ),
                )
        },
    )
}

/// Shows `text` briefly at the bottom of the window the viewer is using.
pub(crate) fn notify(text: &str) {
    notify_on(ACTIVE.with(Cell::get), text);
}

/// Shows `text` briefly at the bottom of the window on `surface` (else the
/// main window's, once that window is gone).
pub(crate) fn notify_on(surface: usize, text: &str) {
    announce_for_accessibility(text);
    let Some(notice) = notice_of(surface).or_else(|| notice_of(0)) else {
        return;
    };
    // A layer already gone (its window closed) shows nothing more.
    if !notice.text.try_set(Some(text.to_owned())) {
        return;
    }
    // The notice is told apart by when it was shown, not by its text: an
    // earlier notice with the same words (blocking a channel, then its
    // group) must not cut this one short when its own time is up.
    notice.shown.update(|n| *n = n.wrapping_add(1));
    let shown = notice.shown.get_untracked();
    // Under the layer's owner, not whatever runs now (a row that closes, a
    // task): NSH cancels the timer with its owner, so it neither stops early
    // nor writes the line after the layer is gone. Its handle is not needed.
    notice.owner.run(|| {
        drop(set_timeout(NOTICE_FOR, move || {
            if notice.shown.get_untracked() == shown {
                notice.text.set(None);
            }
        }));
    });
}
