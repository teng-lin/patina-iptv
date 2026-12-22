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

#[derive(Clone, Copy)]
pub(crate) struct Messages(RateMatchStore);

impl Messages {
    pub(crate) fn new(store: RateMatchStore) -> Self {
        Self(store)
    }

    pub(crate) fn warning(self) -> Option<String> {
        self.0.notice_shown().then(|| {
            tr("The picture goes black briefly to match the frame rate. Back cancels.").to_owned()
        })
    }

    pub(crate) fn question(self) -> &'static str {
        tr("Keep this picture mode?")
    }

    pub(crate) fn label(self, answer: Answer) -> &'static str {
        match answer {
            Answer::Revert => tr("Revert"),
            Answer::Keep => tr("Keep mode"),
        }
    }

    pub(crate) fn trial(self) -> Option<u64> {
        self.0.prompt().map(|prompt| prompt.serial)
    }

    pub(crate) fn mode(self) -> String {
        self.0.prompt().map_or_else(String::new, |p| {
            let hz = iptv_presentation::i18n::decimal(crate::kit::i18n::language(), p.hz, 3);
            let seconds = self.0.remaining_seconds();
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

    pub(crate) fn focus(self) -> usize {
        self.0.focus()
    }

    pub(crate) fn choose(self, serial: u64, answer: Answer) {
        self.0.answer_to(Some(serial), answer);
    }

    pub(crate) fn native_warning(self) -> impl IntoElement {
        crate::kit::toast::line("rate-match-notice", move || self.warning())
    }

    pub(crate) fn native_trial(self, kit: Kit, touch: TouchHook) -> impl IntoElement {
        let size = Scale::new();
        let buttons = [element_ref(), element_ref()];
        effect(move || {
            if self.trial().is_some()
                && let Some(&button) = buttons.get(self.focus())
            {
                drop(request_animation_frame(move |_| {
                    button.set_accessibility_focus()
                }));
            }
        });
        when(
            move || self.trial().is_some(),
            move || {
                let serial = untracked(|| self.trial()).expect("visible mode trial");
                trial_chrome(
                    ui_kit::card_kit(kit, size, 560.0)
                        .test_id("keep-picture-mode")
                        .child(ui_kit::question(size, self.question()))
                        .child(ui_kit::body(size, move || self.mode()))
                        .child(
                            view()
                                .flex_row()
                                .gap(move || size.px(12.0))
                                .child(
                                    ui_kit::button_kit(
                                        kit,
                                        touch,
                                        size,
                                        self.label(Answer::Revert),
                                        move || self.focus() == 0,
                                        move || self.choose(serial, Answer::Revert),
                                    )
                                    .element_ref(&buttons[0]),
                                )
                                .child(
                                    ui_kit::button_kit(
                                        kit,
                                        touch,
                                        size,
                                        self.label(Answer::Keep),
                                        move || self.focus() == 1,
                                        move || self.choose(serial, Answer::Keep),
                                    )
                                    .element_ref(&buttons[1]),
                                ),
                        ),
                )
            },
        )
    }
}

pub(crate) fn trial_chrome(card: impl IntoElement) -> View {
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(card)
}

/// The notice before a switch, and the trial prompt over everything on the
/// video but the question before leaving.
pub(crate) fn layer(warning: impl IntoElement, trial: impl IntoElement) -> View {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(warning)
        .child(trial)
}
