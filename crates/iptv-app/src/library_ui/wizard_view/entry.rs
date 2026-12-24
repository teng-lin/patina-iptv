//! The wizard's text field session. The shared sheet renders its input.

use std::rc::Rc;

use iptv_presentation::wizard::Shown;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::ui_kit::entry::{KitSheet, panel_with_backdrop};
use crate::kit::wizard_words as words;
use crate::stores::wizard::WizardStore;

/// The sheet over the page while a field is edited.
///
/// The remote gets its focus back from here, not from the sheet: the sheet
/// goes with the edit, and Android spends the next arrow press on finding a
/// focus while no view of the app has one.
pub(crate) fn layer(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let editing = computed(move || store.is_editing());
    let was_editing = std::cell::Cell::new(false);
    effect(move || {
        let editing = editing.get();
        if was_editing.replace(editing) && !editing && !untracked(covered) {
            crate::kit::input::focus_remote_root();
        }
    });
    when(
        move || editing.get(),
        move || sheet(store, kit, touch, covered),
    )
}

/// The sheet; made when entry starts, so its input exists only then.
fn sheet(
    store: WizardStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let Some(field) = store.editing_field() else {
        return view();
    };
    let keyboard = if field.is_url() {
        KeyboardType::Url
    } else {
        KeyboardType::Default
    };
    // A late tap must not blur a covering sheet or a new edit of the same field.
    let covered = stored(covered);
    let backdrop = view()
        .absolute()
        .inset_0()
        .test_id("wizard-entry-backdrop")
        .on_press(move || {
            if covered.try_with(|covered| covered()) == Some(false)
                && store.editing_field() == Some(field)
            {
                touch.notify();
                crate::kit::input::dismiss_keyboard();
            }
        });
    panel_with_backdrop(
        kit,
        touch,
        KitSheet {
            label: words::label(field).to_owned(),
            placeholder: words::wizard_placeholder(store.kind(), field),
            keyboard,
            masked: field.is_masked(Shown::Typing),
            current: Rc::new(move || store.editing_text()),
            note: Rc::new(String::new),
            set: Rc::new(move |t: &str| store.set_editing_text(t)),
            done: Rc::new(move || store.commit_editing()),
            cancel: Rc::new(move || store.cancel_editing()),
        },
        Some(backdrop),
    )
}
