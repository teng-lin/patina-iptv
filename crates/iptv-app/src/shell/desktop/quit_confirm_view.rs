//! Card for the desktop quit-during-recording confirmation dialog.

use nsh_core::prelude::*;

use super::quit_confirm::Choice as QuitChoice;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::{i18n::tr, scale::Scale, ui_kit};
use crate::shell::confirmation::{Choice, Confirmation, Kind, Prompt};
use crate::stores::chrome::ChromeStore;

pub(crate) fn layer(chrome: ChromeStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    when(
        move || chrome.quit_confirm().is_some(),
        move || {
            let size = Scale::new();
            let confirmation = Confirmation {
                kind: Kind::Quit,
                read: prompt,
                choose: |chrome, choice| (chrome.hooks().quit_confirm_choose)(choice),
            };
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
                        .child(confirmation.body(chrome, kit, touch, size)),
                )
        },
    )
}

fn prompt(chrome: ChromeStore) -> Prompt<QuitChoice> {
    Prompt {
        title: tr("Patina is recording"),
        body: tr("Quitting stops the recording. What was recorded until then is kept."),
        choices: [
            Choice {
                action: QuitChoice::StopAndQuit,
                id: "quit-confirm-stop",
                label: tr("Stop recording and quit"),
                primary: false,
            },
            Choice {
                action: QuitChoice::Keep,
                id: "quit-confirm-keep",
                label: tr("Keep recording"),
                primary: false,
            },
        ],
        focused: chrome.quit_confirm(),
        disabled: false,
        #[cfg(feature = "mixed-screens")]
        reset_context: None,
    }
}
