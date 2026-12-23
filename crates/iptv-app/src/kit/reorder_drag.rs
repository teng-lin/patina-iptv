//! Reusable drag-to-reorder viewport overlay, grip handle, and selection outline.
//!
//! Used by both `library_ui/organization_view.rs` and `guide/grid.rs` without
//! cross-feature imports.

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::list_rows::{self, ROW};
use crate::kit::presentation::{Finish, finish};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;

pub(crate) const GRIP_COLUMN: f32 = 56.0;
const EDGE: f32 = 44.0;
const MAX_SCROLL_STEP: f32 = 22.0;

/// Callbacks connecting a [`DragList`] viewport to its reorder state owner.
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub(crate) struct DragCallbacks {
    pub(crate) can_grab: Rc<dyn Fn() -> bool>,
    pub(crate) guide_closed: Rc<dyn Fn() -> bool>,
    pub(crate) contents_hidden: Rc<dyn Fn() -> bool>,
    pub(crate) rows_len: Rc<dyn Fn() -> usize>,
    pub(crate) start: Rc<dyn Fn(usize) -> Option<(String, String)>>,
    pub(crate) move_to: Rc<dyn Fn(&str, usize)>,
    pub(crate) finish: Rc<dyn Fn(&str, usize, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Drag {
    from: usize,
    id: String,
    origin_y: f32,
    y: f32,
    grab_offset: f32,
    name: String,
}

#[derive(Clone, Copy)]
pub(crate) struct DragList {
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    rows: ElementRef,
    callbacks: Stored<DragCallbacks>,
    active: Signal<Option<Drag>>,
    scroll: Signal<f32>,
    viewport: Signal<Option<Bounds<Points>>>,
    column: Option<fn() -> f32>,
}

impl DragList {
    pub(crate) fn new(
        kit: Kit,
        touch: TouchHook,
        size: Scale,
        rows: ElementRef,
        callbacks: DragCallbacks,
    ) -> Self {
        Self {
            kit,
            touch,
            size,
            rows,
            callbacks: stored(callbacks),
            active: signal(None),
            scroll: signal(0.0),
            viewport: signal(None),
            column: None,
        }
    }

    pub(crate) fn guide(mut self, column: fn() -> f32) -> Self {
        self.column = Some(column);
        self
    }

    pub(crate) fn active(self) -> bool {
        self.active.with(Option::is_some)
    }

    fn cb(self) -> DragCallbacks {
        self.callbacks.with(|c| c.clone())
    }

    fn pitch(self) -> f32 {
        if self.column.is_some() {
            crate::kit::guide_appearance::channel_row_height(self.size)
        } else {
            list_rows::pitch(self.size, ROW)().0
        }
    }

    pub(crate) fn scrolled(self, event: ScrollEvent) {
        if self.scroll.get_untracked() == event.offset.y.0 {
            return;
        }
        self.scroll.set(event.offset.y.0);
        self.move_row();
    }

    fn start(self, y: f32) {
        let position = (y + self.scroll.get_untracked()).max(0.0);
        let pitch = self.pitch();
        let from = (position / pitch).floor() as usize;
        self.touch.notify();
        batch(|| {
            if let Some((id, name)) = (self.cb().start)(from) {
                self.active.set(Some(Drag {
                    from,
                    id,
                    origin_y: y,
                    y,
                    grab_offset: position - from as f32 * pitch,
                    name,
                }));
            }
        });
    }

    fn dragged(self, delta_y: f32) {
        self.active.update(|drag| {
            if let Some(drag) = drag {
                drag.y = drag.origin_y + delta_y;
            }
        });
        self.move_row();
    }

    fn move_row(self) {
        self.active.with_untracked(|drag| {
            let Some(drag) = drag else { return };
            let top = drag.y + self.scroll.get_untracked() - drag.grab_offset;
            let to = (top / self.pitch()).round().max(0.0) as usize;
            (self.cb().move_to)(&drag.id, to);
        });
    }

    fn finish(self, canceled: bool) {
        let mut drag = None;
        self.active.update(|active| drag = active.take());
        let Some(drag) = drag else { return };
        (self.cb().finish)(&drag.id, drag.from, canceled);
    }

    fn scroll_at_edge(self) {
        let Some(y) = self
            .active
            .with_untracked(|drag| drag.as_ref().map(|drag| drag.y))
        else {
            return;
        };
        let Some(viewport) = self.viewport.get_untracked() else {
            return;
        };
        let height = viewport.size.height.0;
        let edge = self.size.of(EDGE).min(height / 3.0);
        if edge <= 0.0 {
            return;
        }
        let step =
            ((y - height + edge) / edge).clamp(0.0, 1.0) - ((edge - y) / edge).clamp(0.0, 1.0);
        if step == 0.0 {
            return;
        }
        let count = (self.cb().rows_len)();
        let max = (count as f32 * self.pitch() - height).max(0.0);
        let current = self.scroll.get_untracked();
        let next = (current + step * MAX_SCROLL_STEP).clamp(0.0, max);
        if next != current {
            self.rows.scroll_to_offset(px(next), false);
        }
    }

    fn can_grab(self) -> bool {
        (self.cb().can_grab)()
    }

    fn handheld() -> bool {
        matches!(
            idiom(),
            nsh_core::platform::Idiom::Phone | nsh_core::platform::Idiom::Pad
        )
    }

    fn responder(
        self,
        view: View,
        claim: TouchClaim,
        start_y: impl Fn(&ResponderEvent) -> Option<f32> + 'static,
    ) -> View {
        view.claim_touches(claim)
            .keep_touches(true)
            .on_responder_grant(move |event: &ResponderEvent| {
                if let Some(y) = start_y(event) {
                    self.start(y);
                }
            })
            .on_responder_start(move |e: &ResponderEvent| {
                if e.gesture.active_touches > 1 {
                    self.finish(true);
                }
            })
            .on_responder_move(move |e: &ResponderEvent| self.dragged(e.gesture.delta.y.0))
            .on_responder_release(move |e: &ResponderEvent| {
                self.dragged((e.page.y - e.gesture.origin.y).0);
                self.finish(false);
            })
            .on_responder_terminate(move |_: &ResponderEvent| self.finish(true))
    }

    pub(crate) fn with_grips(self, content: View) -> View {
        let size = self.size;
        let style = finish();
        let viewport = element_ref();
        effect(move || {
            let cb = self.cb();
            let closed = (cb.guide_closed)();
            if (closed || (cb.contents_hidden)()) && self.active() {
                untracked(|| self.finish(closed));
            }
        });
        let content = self.responder(
            content,
            TouchClaim::on_start().ask(move |request: &ClaimRequest| {
                if !self.can_grab() {
                    return;
                }
                if let Some(viewport) = self.viewport.get_untracked() {
                    let x = request.event.page.x - viewport.origin.x;
                    let right = self
                        .column
                        .map_or(viewport.size.width, |column| px(column()));
                    if x >= right - self.size.px(GRIP_COLUMN) && x <= right {
                        request.claim();
                    }
                }
            }),
            move |event| {
                self.viewport
                    .get_untracked()
                    .map(|v| (event.page.y - v.origin.y).0)
            },
        );
        content
            .element_ref(&viewport)
            .on_layout(move |_: &Bounds<Points>| {
                drop(spawn(async move {
                    if let Some(layout) = viewport.measure().await {
                        self.viewport.set(Some(Bounds {
                            origin: layout.page,
                            size: layout.frame.size,
                        }));
                    }
                }));
            })
            .child(when(
                move || self.can_grab() && Self::handheld(),
                move || {
                    let strip = view()
                        .test_id("reorder-grip-strip")
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .w(move || size.px(GRIP_COLUMN))
                        .max_h(move || {
                            let count = (self.cb().rows_len)();
                            px(count as f32 * self.pitch())
                        })
                        .focusable(false)
                        .accessibility_elements_hidden(true)
                        .on_press(|| {});
                    let strip = match self.column {
                        Some(column) => strip.left(move || px(column()) - size.px(GRIP_COLUMN)),
                        None => strip.right(px(0.0)),
                    };
                    self.responder(strip, TouchClaim::on_start(), |event| {
                        Some(event.location.y.0)
                    })
                },
            ))
            .child(when(
                move || self.active(),
                move || {
                    let _timer = set_interval(Duration::from_millis(24), move || {
                        self.scroll_at_edge();
                    });
                    view()
                        .absolute()
                        .left(px(0.0))
                        .right(move || {
                            self.column.map_or(px(0.0), |column| {
                                px(self.viewport.with(|bounds| {
                                    bounds.map_or(0.0, |bounds| {
                                        (bounds.size.width.0 - column()).max(0.0)
                                    })
                                }))
                            })
                        })
                        .top(move || {
                            self.active.with(|drag| {
                                px(drag.as_ref().map_or(0.0, |drag| drag.y - drag.grab_offset))
                            })
                        })
                        .h(move || px(self.pitch()))
                        .px(move || size.px(list_rows::INSET))
                        .rounded(px(style.radius(crate::theme::RADIUS)))
                        .bg(move || rgb(style.panel(self.kit.with_theme(|t| t.background.panel))))
                        .pointer_events(PointerEvents::None)
                        .accessibility_elements_hidden(true)
                        .flex_row()
                        .items_center()
                        .child(
                            ui_kit::label(size, move || {
                                self.active.with(|drag| {
                                    drag.as_ref()
                                        .map(|drag| drag.name.clone())
                                        .unwrap_or_default()
                                })
                            })
                            .flex_1(),
                        )
                        // The floating row always has a dark panel. Keep the
                        // normal grip independent of that background.
                        .child(grip_with_color(
                            size,
                            crate::tint(style.accent(0xFFFFFF), crate::theme::TEXT_SECONDARY_ALPHA),
                        ))
                        .child(outline(self.kit, style, || true))
                },
            ))
    }
}

pub(crate) fn handle(size: Scale, row: usize) -> impl IntoElement {
    grip(size)
        .cursor(Cursor::Grab)
        .test_id(&format!("reorder-handle-{row}"))
}

pub(crate) fn grip(size: Scale) -> View {
    grip_with_color(size, ui_kit::secondary())
}

fn grip_with_color(size: Scale, color: Rgba) -> View {
    view()
        .w(move || size.px(GRIP_COLUMN - 2.0 * list_rows::INSET))
        .gap(px(3.0))
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .children((0..3).map(|_| view().w(px(14.0)).h(px(2.0)).rounded(px(1.0)).bg(color)))
}

pub(crate) fn order_outline_kit(kit: Kit, shown: impl Fn() -> bool + 'static) -> View {
    outline(kit, finish(), shown)
}

fn outline(kit: Kit, style: Finish, shown: impl Fn() -> bool + 'static) -> View {
    view()
        .absolute()
        .inset_0()
        .rounded(px(style.radius(crate::theme::RADIUS)))
        .border(px(2.0))
        .border_color(move || rgb(style.accent(kit.with_theme(|t| t.accent.light))))
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
        .pointer_events(PointerEvents::None)
}
