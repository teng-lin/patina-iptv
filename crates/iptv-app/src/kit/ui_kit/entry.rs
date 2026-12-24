//! Shared text-entry sheets with native keyboard focus.

use nsh_core::{element::input, prelude::*};
use std::rc::Rc;

use crate::{
    kit::i18n::tr,
    kit::scale::Scale,
    kit::ui_kit::{self, ERROR},
    tint,
};

/// The sheet's width (dp at full size).
const SHEET_W: f32 = 720.0;

/// What a pure-Kit text sheet edits (no `Ui` parameter).
pub(crate) struct KitSheet {
    pub label: String,
    pub placeholder: &'static str,
    pub keyboard: KeyboardType,
    pub masked: bool,
    pub current: Rc<dyn Fn() -> String>,
    pub note: Rc<dyn Fn() -> String>,
    pub set: Rc<dyn Fn(&str)>,
    pub done: Rc<dyn Fn()>,
    pub cancel: Rc<dyn Fn()>,
}

/// Pure-Kit version of [`sheet_field`].
pub(crate) fn sheet_field_kit(kit: crate::kit::facts::Kit, size: Scale) -> Input {
    ui_kit::field(size, input())
        .border_1()
        .border_color(move || rgb(kit.with_theme(|t| t.accent.light)))
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
}

/// Pure-Kit version of [`frame`].
pub(crate) fn frame_kit(kit: crate::kit::facts::Kit, size: Scale) -> (View, View) {
    let outer = view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .items_center()
        .pt(move || size.px(40.0))
        .bg(tint(0x000000, 0xA0));
    (
        outer,
        ui_kit::card_kit(kit, size, SHEET_W).gap(move || size.px(14.0)),
    )
}

/// Pure-Kit version of [`sheet_buttons`].
pub(crate) fn sheet_buttons_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    size: Scale,
    cancel: impl Fn() + 'static,
    done: impl Fn() + 'static,
) -> View {
    view()
        .flex_row()
        .gap(move || size.px(12.0))
        .justify_end()
        .child(ui_kit::button_kit(
            kit,
            touch,
            size,
            move || tr("Cancel"),
            || false,
            cancel,
        ))
        .child(ui_kit::button_kit(
            kit,
            touch,
            size,
            move || tr("Done"),
            || false,
            done,
        ))
}

/// Pure-Kit version of [`panel`]: no `Ui`, takes `Kit` and `TouchHook`.
pub(crate) fn panel_kit(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    sheet: KitSheet,
) -> View {
    panel_with_backdrop(kit, touch, sheet, None)
}

/// Keep the backdrop behind the card so input and button taps stay independent.
pub(crate) fn panel_with_backdrop(
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    sheet: KitSheet,
    backdrop: Option<View>,
) -> View {
    let KitSheet {
        label,
        placeholder,
        keyboard,
        masked,
        current,
        note,
        set,
        done,
        cancel,
    } = sheet;
    let has_note = {
        let note = note.clone();
        move || !note().is_empty()
    };
    let on_submit = done.clone();
    let size = Scale::new();
    let (outer, card) = frame_kit(kit, size);
    outer.children(backdrop).child(
        card.child(ui_kit::title(size, label))
            .child(
                sheet_field_kit(kit, size)
                    .value(move || current())
                    .on_change(move |t: &str| set(t))
                    .on_submit(move |_: &str| on_submit())
                    .auto_focus(true)
                    .masked(masked)
                    .keyboard_type(keyboard)
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .placeholder(placeholder),
            )
            .child(when(has_note, move || {
                let note = note.clone();
                ui_kit::caption(size, move || note()).text_color(rgb(ERROR))
            }))
            .child(
                view()
                    .flex_row()
                    .gap(move || size.px(12.0))
                    .justify_end()
                    .child(ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Cancel"),
                        || false,
                        move || cancel(),
                    ))
                    .child(ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Done"),
                        || false,
                        move || done(),
                    )),
            ),
    )
}
