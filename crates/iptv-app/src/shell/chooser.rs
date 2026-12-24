//! Pure view for translucent choosers over full-screen video and the leave
//! confirmation chooser (`ChooserStore`).

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_presentation::chooser::Kind;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::presentation::{Finish, finish};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::chooser::ChooserStore;
use crate::theme::{FOCUSED_CELL, RADIUS, RADIUS_LARGE};
use crate::tint;

/// Rows shown at once; longer lists scroll (seven fit a TV's 540 dp).
const MAX_ROWS: usize = 7;
/// Older bundles eagerly build every chooser cell.
#[cfg(feature = "mixed-screens")]
const MAX_EAGER_ROWS: usize = 64;

#[cfg(feature = "mixed-screens")]
fn mixed_rows(kind: Option<Kind>, count: usize, virtual_rows: bool) -> bool {
    // A bundle without the capability keeps the original bounded slot contract.
    if !virtual_rows {
        return kind.is_some_and(|k| k != Kind::AirPlay) && count <= MAX_EAGER_ROWS;
    }
    match kind {
        Some(Kind::Presented(
            "playback-tracks" | "playback-picture" | "playback-delay" | "playback-volume"
            | "playback-sleep" | "playback-more",
        )) => true,
        // This existing small slot carries only the localized No and Yes choices.
        Some(Kind::Leave) => count <= MAX_EAGER_ROWS,
        // No receiver, history, deletion or unknown presenter data in the new list.
        _ => false,
    }
}

pub(crate) struct Placement {
    pub(crate) leave: bool,
    pub(crate) surface: usize,
}

/// The choosers' layer: `leave` for the question before leaving, over
/// every screen; else the others, over the video. Each shows only its own.
pub(crate) fn layer(
    store: ChooserStore,
    kit: Kit,
    touch: TouchHook,
    placement: Placement,
    bottom_inset: impl Fn() -> f32 + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    airplay_slot: impl Fn() -> View + 'static,
) -> impl IntoElement {
    let Placement {
        leave,
        surface: _surface,
    } = placement;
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
    // The layer outlives individual choosers. Keep casting, system pickers
    // and confirmations on their native colors even after a playback list.
    let surface = finish();
    let ordinary = computed(move || matches!(kind(), Some(Kind::History | Kind::Presented(_))));
    let style = move || {
        if ordinary.get() {
            surface
        } else {
            Finish::default()
        }
    };
    let list_height = move || {
        let content = count().clamp(1, MAX_ROWS) as f32 * list_rows::pitch(size, ROW)().0;
        let limit = crate::kit::viewport::size().height.0 * 0.7;
        px(if limit > 0.0 {
            content.min(limit)
        } else {
            content
        })
    };
    let native_rows = move || {
        nsh_core::element::list(count, move |at| row(store, kit, touch, size, at, style))
            .keys(move || store.row_keys(leave))
            .estimated_item_size(list_rows::pitch(size, ROW))
            .element_ref(&list)
            .test_id(items_id(leave))
            .flex_shrink(1.0)
            .min_h(px(0.0))
            .h(list_height)
    };
    #[cfg(feature = "mixed-screens")]
    let rows = if let Some(slot) = crate::mixed::chooser_slot(_surface, leave) {
        let shown = computed(move || {
            slot.get().is_some()
                && mixed_rows(
                    kind(),
                    count(),
                    crate::mixed::custom_surface("virtual-chooser"),
                )
        });
        let model = model::ChooserModel {
            store,
            touch,
            shown,
            covered: computed(covered),
            style: computed(move || model::ChooserStyle {
                keys_shown: kit.keys_shown(),
                row_height: list_rows::pitch(size, ROW)().0 - 2.0 * size.whole(list_rows::GAP),
                row_gap: size.whole(list_rows::GAP),
                row_inset: size.px(list_rows::INSET).0,
                font_size: size.text_px(crate::kit::fonts::LIST_ITEM).0,
            }),
        };
        if leave {
            crate::mixed::bind_chooser::<true>(_surface, model);
        } else {
            crate::mixed::bind_chooser::<false>(_surface, model);
        }
        when(
            move || shown.get(),
            move || slot.place(move |host| host.flex_shrink(1.0).min_h(px(0.0)).h(list_height)),
        )
        .otherwise(native_rows)
        .into_element()
    } else {
        native_rows().into_element()
    };
    #[cfg(not(feature = "mixed-screens"))]
    let rows = native_rows().into_element();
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
        .child(panel(store, kit, leave, size, style, airplay_slot, rows))
}

fn items_id(leave: bool) -> &'static str {
    if leave {
        "leave-items"
    } else {
        "chooser-items"
    }
}

fn row(
    store: ChooserStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
    style: impl Fn() -> Finish + Copy + 'static,
) -> View {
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
    // Use the native fixed pitch but choose the finish by the current kind.
    list_rows::row_with(size, || ROW, || Mark::Plain)
        .rounded(move || px(style().radius(RADIUS)))
        .bg(move || match mark() {
            Mark::Focused => rgb(style().focus(FOCUSED_CELL)),
            other => other.bg(),
        })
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

fn panel(
    store: ChooserStore,
    kit: Kit,
    leave: bool,
    size: Scale,
    style: impl Fn() -> Finish + Copy + 'static,
    airplay_slot: impl Fn() -> View + 'static,
    rows: AnyElement,
) -> View {
    let kind = move || store.kind_for(leave);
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
        .rounded(move || px(style().radius(RADIUS_LARGE)))
        // Translucent over moving video, like the reference's choosers.
        .bg(move || tint(style().panel(kit.with_theme(|t| t.background.panel)), 0xD0))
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
        .child(rows)
}

#[cfg(all(test, feature = "mixed-screens"))]
mod tests {
    use super::*;

    #[test]
    fn large_choosers_require_a_virtual_bundle_and_ordinary_presenter() {
        let tracks = Some(Kind::Presented("playback-tracks"));
        assert!(mixed_rows(tracks, 64, false));
        assert!(!mixed_rows(tracks, 65, false));
        assert!(mixed_rows(tracks, 65, true));
        assert!(mixed_rows(tracks, 10_000, true));
        assert!(mixed_rows(Some(Kind::Leave), 2, true));
        for kind in [
            None,
            Some(Kind::AirPlay),
            Some(Kind::Cast),
            Some(Kind::History),
            Some(Kind::RemoveMissing),
            Some(Kind::ClearRecent),
            Some(Kind::Presented("unknown")),
        ] {
            for count in [2, 65] {
                assert!(!mixed_rows(kind, count, true));
            }
        }
    }
}
