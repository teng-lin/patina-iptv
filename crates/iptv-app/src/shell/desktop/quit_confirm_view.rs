//! View for the desktop quit-during-recording confirmation dialog (`quit_confirm.rs`).

use std::rc::Rc;

use nsh_core::prelude::*;

use super::quit_confirm::Choice;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::ui_kit;
use crate::stores::chrome::ChromeStore;

pub(crate) fn layer(
    chrome: ChromeStore,
    kit: Kit,
    touch: TouchHook,
    on_choose: Rc<dyn Fn(Choice)>,
) -> impl IntoElement {
    when(
        move || chrome.quit_confirm().is_some(),
        move || sheet(chrome, kit, touch, Rc::clone(&on_choose)),
    )
}

fn sheet(chrome: ChromeStore, kit: Kit, touch: TouchHook, on_choose: Rc<dyn Fn(Choice)>) -> View {
    let size = crate::kit::scale::Scale::new();
    let focused = move |choice| move || chrome.quit_confirm() == Some(choice);
    let stop_choose = Rc::clone(&on_choose);
    let keep_choose = on_choose;
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(crate::tint(0, 190))
        .test_id("quit-confirm")
        .child(
            ui_kit::dialog_card_kit(kit, size, 560.0)
                .role(AccessibilityRole::Alert)
                .child(ui_kit::title(size, move || tr("Patina is recording")))
                .child(ui_kit::body(size, move || {
                    tr("Quitting stops the recording. What was recorded until then is kept.")
                }))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(move || size.px(12.0))
                        .pt(move || size.px(8.0))
                        .child(
                            ui_kit::button_kit(
                                kit,
                                touch,
                                size,
                                move || tr("Stop recording and quit"),
                                focused(Choice::StopAndQuit),
                                move || stop_choose(Choice::StopAndQuit),
                            )
                            .test_id("quit-confirm-stop"),
                        )
                        .child(
                            ui_kit::button_kit(
                                kit,
                                touch,
                                size,
                                move || tr("Keep recording"),
                                focused(Choice::Keep),
                                move || keep_choose(Choice::Keep),
                            )
                            .test_id("quit-confirm-keep"),
                        ),
                ),
        )
}
