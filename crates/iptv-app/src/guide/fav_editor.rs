//! The favorites editor overlay for the list on screen (from the menu's
//! "Manage favorites…"): a star per channel, OK toggles, Right adds the
//! list, Back leaves. Up from the first row focuses the toolbar.
//! "Remove all" asks for confirmation with Cancel focused. Changes are saved
//! by channel key (`favorites.rs`) at once.

use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{CAPTION, LIST_ITEM, SANS, TITLE};
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::stores::favorites_editor::{FavoritesEditorStore, Interaction};
use crate::theme::LIST_TEXT;

pub(crate) mod model;
use model::{CONFIRMATION, Control, TOOLBAR};

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct FavoritesSlots {
    pub(crate) header: Prop<Option<Slot>>,
    pub(crate) menu: Prop<Option<Slot>>,
}

#[derive(Clone, Copy, Default)]
struct Chrome {
    #[cfg(feature = "mixed-screens")]
    slots: Option<FavoritesSlots>,
}

impl Chrome {
    fn place<E: IntoElement>(self, _menu: bool, native: impl Fn() -> E + 'static) -> AnyElement {
        #[cfg(feature = "mixed-screens")]
        if let Some(slots) = self.slots {
            let slot = if _menu { slots.menu } else { slots.header };
            return when(
                move || slot.get().is_some(),
                move || slot.place(|host| host.min_w(px(0.0))),
            )
            .otherwise(native)
            .into_element();
        }
        native().into_element()
    }
}

pub(crate) fn layer(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    editor(store, kit, touch, covered, Scale::new(), Chrome::default())
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    slots: Option<FavoritesSlots>,
    bind: impl FnOnce(model::pilot::Model),
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let Some(slots) = slots else {
        return layer(store, kit, touch, covered).into_element();
    };
    let size = Scale::new();
    bind(model::pilot::Model {
        store,
        touch,
        covered: computed(covered),
        header: computed(move || slots.header.get().is_some()),
        menu: computed(move || slots.menu.get().is_some()),
        layout: computed(move || model::pilot::Layout {
            scale: size.get(),
            keys_shown: kit.keys_shown(),
            title: size.text_px(TITLE).0,
            body: size.text_px(crate::kit::fonts::LIST_SECONDARY).0,
            caption: size.text_px(CAPTION).0,
            button: size.text_px(crate::kit::ui_kit::BUTTON).0,
        }),
    });
    editor(
        store,
        kit,
        touch,
        covered,
        size,
        Chrome { slots: Some(slots) },
    )
    .into_element()
}

fn editor(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    size: Scale,
    chrome: Chrome,
) -> impl IntoElement {
    let open = move || store.is_open();
    let list = element_ref();
    let focus = computed(move || store.focus());
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let count = move || store.len();
    let row = move |at: Position| {
        let entry = computed(move || store.row(at.index()));
        let starred = move || entry.with(|r| r.as_ref().is_some_and(|r| r.starred));
        let focused = move || kit.keys_shown() && store.row_focused(at.index());
        let mark = move || Mark::of(focused(), false);
        let target = signal(None);
        effect(move || target.set(store.row_target(at.index())));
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
                let Some(target) = target.get_untracked() else {
                    return;
                };
                let current =
                    || untracked(|| !covered() && store.row_target(target.index) == Some(target));
                if current() {
                    touch.notify();
                    if current() {
                        store.press_row(target.index);
                    }
                }
            })
            // The channel name and target stay in the native list.
            .child(view().w(move || size.px(LIST_ITEM + 4.0)).child(paint(
                move || DisplayRow {
                    role: "favorite".into(),
                    title: if starred() { "★" } else { "☆" }.into(),
                    selected: starred(),
                    focused: focused(),
                    font_size: size.text_px(LIST_ITEM).0,
                    ..Default::default()
                },
                move || {
                    text(move || if starred() { "★" } else { "☆" })
                        .text_size(move || size.text_px(LIST_ITEM))
                        .text_color(move || {
                            if starred() && mark() != Mark::Focused {
                                rgb(kit.with_theme(|t| t.accent.light))
                            } else if starred() {
                                mark().text()
                            } else {
                                mark().secondary()
                            }
                        })
                },
            )))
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
                    if store.is_open() && store.clear_confirmation().is_none() && !covered() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .child(chrome.place(false, move || {
                    native_header(store, kit, touch, covered, size)
                })),
        )
        .child(
            nsh_core::element::list(count, row)
                .test_id("favorites-native-rows")
                .accessibility_elements_hidden(move || store.clear_confirmation().is_some())
                .pointer_events(move || {
                    if store.is_open() && store.clear_confirmation().is_none() && !covered() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .estimated_item_size(list_rows::pitch(size, ROW))
                .element_ref(&list)
                .flex_1(),
        )
        .child(clear_confirmation(store, kit, touch, covered, size, chrome))
}

fn native_button(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    control: Control,
    state: Interaction,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    crate::kit::ui_kit::button_kit(
        kit,
        TouchHook::new(|| {}),
        size,
        move || control.label(),
        move || control.focused(store),
        move || control.dispatch(store, state, touch, || !covered()),
    )
}

fn native_header(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    size: Scale,
) -> impl IntoElement {
    view()
        .gap(px(12.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(move || model::title(store))
                        .flex_1()
                        .font_family(SANS)
                        .text_size(move || size.text_px(TITLE))
                        .text_color(rgb(LIST_TEXT)),
                )
                .child(dynamic(move || {
                    let Some(state) = store.interaction() else {
                        return Vec::new();
                    };
                    TOOLBAR
                        .map(|control| {
                            native_button(store, kit, touch, size, control, state, covered)
                        })
                        .into_iter()
                        .collect::<Vec<_>>()
                })),
        )
        .child(
            text(move || model::hint(kit.keys_shown()))
                .font_family(SANS)
                .text_size(move || size.text_px(CAPTION))
                .text_color(Mark::Plain.secondary()),
        )
}

fn clear_confirmation(
    store: FavoritesEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    size: Scale,
    chrome: Chrome,
) -> impl IntoElement {
    when(
        move || store.clear_confirmation().is_some(),
        move || {
            let (outer, card) = crate::kit::ui_kit::entry::frame_kit(kit, size);
            outer
                .on_press(|| {})
                .test_id("favorites-clear-confirmation")
                .child(card.child(chrome.place(true, move || {
                    view()
                        .gap(move || size.px(14.0))
                        .child(crate::kit::ui_kit::title(size, model::confirmation_title))
                        .child(crate::kit::ui_kit::body(size, model::confirmation_message))
                        .child(dynamic(move || {
                            let Some(state) = store.interaction().filter(|state| state.confirming)
                            else {
                                return Vec::new();
                            };
                            CONFIRMATION
                                .map(|control| {
                                    native_button(store, kit, touch, size, control, state, covered)
                                })
                                .into_iter()
                                .collect::<Vec<_>>()
                        }))
                })))
        },
    )
}
