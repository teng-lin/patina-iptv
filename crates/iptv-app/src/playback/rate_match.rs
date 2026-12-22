//! Pure view for the frame-rate matching notice and trial prompt overlay.
//!
//! Policy and state live in [`crate::stores::rate_match::RateMatchStore`].

use iptv_presentation::rate_match::Answer;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::rate_match::RateMatchStore;

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) serial: u64,
    pub(crate) question: String,
    pub(crate) message: String,
    pub(crate) revert_label: String,
    pub(crate) keep_label: String,
    pub(crate) focus: usize,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: RateMatchStore,
    touch: TouchHook,
}

#[cfg(feature = "mixed-screens")]
impl Model {
    pub(crate) fn new(store: RateMatchStore, touch: TouchHook) -> Self {
        Self { store, touch }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.prompt_open()
    }

    pub(crate) fn serial(self) -> Option<u64> {
        self.store.prompt().map(|p| p.serial)
    }

    pub(crate) fn snapshot(self) -> Option<Snapshot> {
        let prompt = self.store.prompt()?;
        Some(Snapshot {
            serial: prompt.serial,
            question: tr("Keep this picture mode?").to_owned(),
            message: prompt_message(self.store),
            revert_label: tr("Revert").to_owned(),
            keep_label: tr("Keep mode").to_owned(),
            focus: self.store.focus(),
        })
    }

    pub(crate) fn answer(self, serial: u64, choice: Answer) -> bool {
        if self.store.prompt_serial_untracked() != Some(serial) {
            return false;
        }
        self.touch.notify();
        self.store.answer_to(Some(serial), choice);
        true
    }
}

fn prompt_message(store: RateMatchStore) -> String {
    store.prompt().map_or_else(String::new, |p| {
        let hz = iptv_presentation::i18n::decimal(crate::kit::i18n::language(), p.hz, 3);
        let seconds = store.remaining_seconds();
        trf(
            "{lines}p, {hz} Hz. Going back in {seconds} s.",
            &[
                ("lines", p.lines.into()),
                ("hz", (&hz).into()),
                ("seconds", seconds.into()),
            ],
        )
    })
}

/// The notice before a switch, and the trial prompt over everything on the
/// video but the question before leaving.
#[cfg(not(feature = "mixed-screens"))]
pub(crate) fn layer(store: RateMatchStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    layer_with_prompt(store, kit, touch)
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    slot: Option<Prop<Option<Slot>>>,
    bind: impl Fn(Model) + Copy + 'static,
    store: RateMatchStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    if let Some(slot) = slot {
        bind(Model::new(store, touch));
        return layer_with_prompt(store, kit, touch, Some(slot));
    }
    layer_with_prompt(store, kit, touch, None)
}

fn layer_with_prompt(
    store: RateMatchStore,
    kit: Kit,
    touch: TouchHook,
    #[cfg(feature = "mixed-screens")] slot: Option<Prop<Option<Slot>>>,
) -> impl IntoElement {
    let notice = move || {
        store.notice_shown().then(|| {
            tr("The picture goes black briefly to match the frame rate. Back cancels.").to_owned()
        })
    };
    let size = Scale::new();
    let buttons = [element_ref(), element_ref()];
    effect(move || {
        let open = store.prompt_open();
        let focus = store.focus();
        #[cfg(feature = "mixed-screens")]
        if slot.is_some_and(|s| s.get().is_some()) {
            return;
        }
        if open && let Some(&button) = buttons.get(focus) {
            drop(request_animation_frame(move |_| {
                button.set_accessibility_focus()
            }));
        }
    });
    let mode = move || prompt_message(store);
    let native_prompt = move || {
        let serial = store.prompt_serial_untracked();
        view()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .child(
                ui_kit::card_kit(kit, size, 560.0)
                    .test_id("keep-picture-mode")
                    .child(ui_kit::question(size, tr("Keep this picture mode?")))
                    .child(ui_kit::body(size, mode))
                    .child(
                        view()
                            .flex_row()
                            .gap(move || size.px(12.0))
                            .child(
                                ui_kit::button_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Revert"),
                                    move || store.focus() == 0,
                                    move || store.answer_to(serial, Answer::Revert),
                                )
                                .element_ref(&buttons[0]),
                            )
                            .child(
                                ui_kit::button_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Keep mode"),
                                    move || store.focus() == 1,
                                    move || store.answer_to(serial, Answer::Keep),
                                )
                                .element_ref(&buttons[1]),
                            ),
                    ),
            )
    };
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(crate::kit::toast::line("rate-match-notice", notice))
        .child(when(
            move || store.prompt_open(),
            move || {
                #[cfg(feature = "mixed-screens")]
                if let Some(slot) = slot {
                    return when(
                        move || slot.get().is_some(),
                        move || {
                            slot.place(|s| {
                                s.absolute()
                                    .inset_0()
                                    .pointer_events(PointerEvents::BoxNone)
                            })
                        },
                    )
                    .otherwise(native_prompt)
                    .into_element();
                }
                native_prompt().into_element()
            },
        ))
}
