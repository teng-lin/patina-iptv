//! Pure view for translucent choosers over full-screen video and the leave
//! confirmation chooser (`ChooserStore`).

use iptv_presentation::chooser::Kind;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::chooser::ChooserStore;
use crate::theme::RADIUS_LARGE;
use crate::tint;

/// Rows shown at once; longer lists scroll (seven fit a TV's 540 dp).
const MAX_ROWS: usize = 7;

/// The choosers' layer: `leave` for the question before leaving, over
/// every screen; else the others, over the video. Each shows only its own.
pub(crate) fn layer(
    store: ChooserStore,
    kit: Kit,
    touch: TouchHook,
    leave: bool,
    bottom_inset: impl Fn() -> f32 + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    airplay_slot: impl Fn() -> View + 'static,
) -> impl IntoElement {
    let open = move || store.is_open(leave);
    let width = signal(None);
    if !leave {
        store.bind_presented(width);
    }
    let count = move || store.count(leave);
    let size = Scale::new();
    let list = element_ref();
    let focus = computed(move || store.focus(leave));
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let kind = move || store.kind_for(leave);
    // Mounted while closed: nothing in it says `PointerEvents::Auto`
    // (`channels_view::layer`).
    view()
        .absolute()
        .inset_0()
        // This layer still measures the local window when a short chooser
        // hides the bar, including in an auxiliary player window.
        .on_layout(move |bounds: &Bounds<Points>| {
            let measured = (bounds.size.width.0 > 0.0).then_some(bounds.size.width.0);
            if width.get_untracked() != measured {
                width.set(measured);
            }
        })
        // At the right, clear of the panels at the bottom.
        .items_end()
        .justify_center()
        .pt_safe_area()
        .p(px(40.0))
        // Clear of the play bar while it shows.
        .pb(move || px(bottom_inset()))
        .test_id(if leave {
            "leave-layer"
        } else {
            "chooser-layer"
        })
        .accessibility_elements_hidden(covered)
        .opacity(move || if open() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if open() {
                PointerEvents::BoxNone
            } else {
                PointerEvents::None
            }
        })
        // A tap beside the chooser closes it (the play bar, over this
        // layer, keeps its own presses).
        .child(
            view()
                .absolute()
                .inset_0()
                .label(move || tr("Close the chooser"))
                .on_press(move || {
                    touch.notify();
                    store.close();
                }),
        )
        .child(panel(
            store,
            kit,
            touch,
            leave,
            size,
            list,
            count,
            kind,
            airplay_slot,
        ))
}

fn row(store: ChooserStore, kit: Kit, touch: TouchHook, size: Scale, at: Position) -> View {
    // Cells are recycled while a long list scrolls: read `at` where used,
    // once per binding (a second read panics when the row goes mid-flush).
    let entry = move || store.row(at.index());
    let pick = signal(None);
    effect(move || pick.set(store.presented_pick(at.index())));
    let mark = move || {
        Mark::of(
            kit.keys_shown() && entry().is_some_and(|r| r.focused),
            false,
        )
    };
    list_rows::row(size, ROW, mark)
        .role(move || {
            if store.row(at.index()).is_some_and(|r| r.is_action) {
                AccessibilityRole::Button
            } else {
                AccessibilityRole::Option
            }
        })
        .accessibility_state(move || {
            let row = store.row(at.index());
            let selected = row.as_ref().is_some_and(|r| r.checked);
            let is_action = row.as_ref().is_some_and(|r| r.is_action);
            AccessibilityState {
                selected,
                disabled: row.as_ref().is_some_and(|r| r.disabled),
                checked: (!is_action).then_some(if selected {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            }
        })
        .on_press(move || {
            let index = at.index();
            store.press_row(index, pick.get_untracked(), move || touch.notify());
        })
        .child(
            list_rows::name(size, move || {
                entry().map_or_else(String::new, |r| {
                    format!("{}{}", if r.checked { "✓  " } else { "    " }, r.label)
                })
            })
            .text_color(move || mark().text()),
        )
}

#[allow(clippy::too_many_arguments)]
fn panel(
    store: ChooserStore,
    kit: Kit,
    touch: TouchHook,
    leave: bool,
    size: Scale,
    list: ElementRef,
    count: impl Fn() -> usize + Copy + 'static,
    kind: impl Fn() -> Option<Kind> + Copy + 'static,
    airplay_slot: impl Fn() -> View + 'static,
) -> View {
    view()
        .test_id(if leave {
            "leave-panel"
        } else {
            "chooser-panel"
        })
        // Never wider than the window (an iPad's narrowest windows).
        .max_w(percentage(1.0))
        // Nor taller than the room between the safe area and the
        // play bar: the list scrolls in what is left.
        .max_h(percentage(1.0))
        .w(move || {
            size.px(if kind() == Some(Kind::History) {
                520.0
            } else {
                380.0
            })
        })
        .p(px(12.0))
        .gap(px(2.0))
        .rounded(px(RADIUS_LARGE))
        // Translucent over moving video, like the reference's choosers.
        .bg(move || tint(kit.with_theme(|t| t.background.panel), 0xD0))
        .child(
            ui_kit::heading(size, move || {
                if kind().is_some() {
                    store.heading()
                } else {
                    String::new()
                }
            })
            .px(move || size.px(list_rows::INSET))
            .py(move || size.px(8.0)),
        )
        .child(if leave { view() } else { airplay_slot() })
        .child(when(
            move || !leave && store.discovery_message().is_some(),
            move || {
                let message = computed(move || store.discovery_message());
                effect(move || {
                    if let Some(message) = message.get() {
                        announce_for_accessibility(message);
                    }
                });
                ui_kit::caption(size, move || message.get().unwrap_or_default().to_owned())
                    .px(move || size.px(list_rows::INSET))
                    .py(move || size.px(4.0))
            },
        ))
        .child(
            nsh_core::element::list(count, move |at| row(store, kit, touch, size, at))
                // Preserve a press across updates to the action list.
                .keys(move || store.row_keys(leave))
                .estimated_item_size(list_rows::pitch(size, ROW))
                .element_ref(&list)
                .test_id(if leave {
                    "leave-items"
                } else {
                    "chooser-items"
                })
                .flex_shrink(1.0)
                .min_h(px(0.0))
                .h(move || {
                    let content =
                        count().clamp(1, MAX_ROWS) as f32 * list_rows::pitch(size, ROW)().0;
                    let limit = crate::kit::viewport::size().height.0 * 0.7;
                    px(if limit > 0.0 {
                        content.min(limit)
                    } else {
                        content
                    })
                }),
        )
}
