//! The favorites editor overlay for the list on screen (from the menu's
//! "Manage favorites…"): a star per channel, OK toggles, Right adds the
//! list, Back leaves. Up from the first row focuses the toolbar.
//! "Remove all" asks for confirmation with Cancel focused. Changes are saved
//! by channel key (`favorites.rs`) at once.

use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{CAPTION, LIST_ITEM, SANS, TITLE};
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::stores::favorites_editor::FavoritesEditorStore;
use crate::theme::LIST_TEXT;

pub(crate) fn layer(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let open = move || store.is_open();
    let size = Scale::new();
    let list = element_ref();
    let focus = computed(move || store.focus());
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let count = move || store.len();
    let title = move || {
        store.header().map_or_else(String::new, |h| {
            let group = crate::kit::i18n::group_label(h.group);
            trf(
                "Favorites · {group} · {starred} of {total}",
                &[
                    ("group", group.as_str().into()),
                    ("starred", h.starred.into()),
                    ("total", h.total.into()),
                ],
            )
        })
    };
    let button = move |label: &'static str, control: usize, act: fn(FavoritesEditorStore)| {
        crate::kit::ui_kit::button_kit(
            kit,
            touch,
            size,
            move || tr(label),
            move || store.focused_control() == Some(control),
            move || act(store),
        )
    };
    let row = move |at: Position| {
        let entry = computed(move || store.row(at.index()));
        let starred = move || entry.with(|r| r.as_ref().is_some_and(|r| r.starred));
        let focused = move || kit.keys_shown() && store.row_focused(at.index());
        let mark = move || Mark::of(focused(), false);
        list_rows::row(size, ROW, mark)
            .role(AccessibilityRole::Checkbox)
            .accessibility_state(move || AccessibilityState {
                checked: Some(if starred() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .flex_row()
            .items_center()
            .justify_start()
            .gap(px(16.0))
            .on_press(move || {
                touch.notify();
                store.press_row(at.index());
            })
            .child(
                text(move || if starred() { "★" } else { "☆" })
                    .w(move || size.px(LIST_ITEM + 4.0))
                    .text_size(move || size.text_px(LIST_ITEM))
                    .text_color(move || {
                        if starred() && mark() != Mark::Focused {
                            rgb(kit.with_theme(|t| t.accent.light))
                        } else if starred() {
                            mark().text()
                        } else {
                            mark().secondary()
                        }
                    }),
            )
            .child(
                list_rows::name(size, move || {
                    entry.with(|r| r.as_ref().map_or_else(String::new, |r| r.name.clone()))
                })
                .text_color(move || mark().text()),
            )
    };
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .px(px(48.0))
        .py(px(24.0))
        .gap(px(12.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
        .test_id("favorites-editor")
        .accessibility_elements_hidden(covered)
        .opacity(move || if open() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if open() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .child(
            view()
                .accessibility_elements_hidden(move || store.clear_confirmation().is_some())
                .pointer_events(move || {
                    if store.is_open() && store.clear_confirmation().is_none() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(title)
                        .flex_1()
                        .font_family(SANS)
                        .text_size(move || size.text_px(TITLE))
                        .text_color(rgb(LIST_TEXT)),
                )
                .child(button("Add all", 0, |s| s.set_group()))
                .child(button("Remove all", 1, |s| s.request_clear()))
                .child(button("Done", 2, |s| s.close())),
        )
        .child(
            text(move || {
                if kit.keys_shown() {
                    tr("OK add or remove   ▲ toolbar above first channel   ▶ add all in this list   Back done")
                } else {
                    tr("Tap a channel to add or remove it")
                }
            })
            .font_family(SANS)
            .text_size(move || size.text_px(CAPTION))
            .text_color(Mark::Plain.secondary())
            .accessibility_elements_hidden(move || store.clear_confirmation().is_some()),
        )
        .child(
            nsh_core::element::list(count, row)
                .accessibility_elements_hidden(move || store.clear_confirmation().is_some())
                .pointer_events(move || {
                    if store.is_open() && store.clear_confirmation().is_none() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .estimated_item_size(list_rows::pitch(size, ROW))
                .element_ref(&list)
                .flex_1(),
        )
        .child(clear_confirmation(store, kit, touch, size))
}

fn clear_confirmation(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    when(
        move || store.clear_confirmation().is_some(),
        move || {
            let (outer, card) = crate::kit::ui_kit::entry::frame_kit(kit, size);
            outer
                .on_press(|| {})
                .test_id("favorites-clear-confirmation")
                .child(
                    card.child(crate::kit::ui_kit::title(size, move || {
                        tr("Remove all favorites in this list?")
                    }))
                    .child(crate::kit::ui_kit::body(size, move || {
                        tr("Only channels in this list will be removed from favorites.")
                    }))
                    .child(crate::kit::ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Cancel"),
                        move || store.clear_confirmation() == Some(false),
                        move || store.resolve_clear(false),
                    ))
                    .child(crate::kit::ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Remove all"),
                        move || store.clear_confirmation() == Some(true),
                        move || store.resolve_clear(true),
                    )),
                )
        },
    )
}
