//! The "Is this…?" card over a game on a channel nobody verified
//! (Sports), and the small "not verified" tag that stays in the corner
//! once it hides. `root::sports_watch` holds what they show and does what
//! their buttons say; the card takes the arrows and OK while it shows
//! (`shell::input`), with **Not sure yet** focused, so a stray OK saves
//! nothing.

use iptv_core::sports::leagues::GameNoun;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::{Scale, tv_hint_size};
use crate::kit::ui_kit;
use crate::root::sports_watch::{
    Answer, Question, answer, answer_button, details_event, question, unverified_tag,
};
use crate::theme::{LIST_TEXT, RADIUS};
use crate::tint;

/// The card and tag over the video. The desktop play bar steps aside while
/// the question is visible so the answer row stays reachable by pointer.
pub(crate) fn layer(ui: Owner, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let question = computed(move || question(ui));
    let noun = computed(move || {
        question
            .with(|question| {
                question.as_ref().and_then(|_| {
                    let event = details_event(ui)?;
                    let event = crate::root::sports::store(ui)?.event(&event)?;
                    Some(GameNoun::for_league(&event.league.0))
                })
            })
            .unwrap_or_default()
    });
    let tag = computed(move || unverified_tag(ui));
    let size = Scale::new();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || tag.with(Option::is_some),
            move || {
                text(move || tag.get().unwrap_or_default())
                    .test_id("game-unverified-tag")
                    .absolute()
                    .top(move || px(safe_area().top.0 + size.of(24.0)))
                    .right(move || px(safe_area().right.0 + size.of(24.0)))
                    .px(move || size.px(12.0))
                    .py(move || size.px(6.0))
                    .rounded(px(RADIUS))
                    .bg(tint(0x000000, 0xC0))
                    .text_size(move || tv_hint_size(size.text_px(16.0)))
                    .text_color(rgb(LIST_TEXT))
                    .pointer_events(PointerEvents::None)
            },
        ))
        .child(when(
            move || question.with(Option::is_some),
            move || card(ui, question, noun, kit, touch, size),
        ))
}

fn card(
    ui: Owner,
    question: Memo<Option<Question>>,
    noun: Memo<GameNoun>,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> View {
    let field = move |read: fn(&Question) -> String| {
        move || question.with(|q| q.as_ref().map(read).unwrap_or_default())
    };
    let button = move |which: Answer| {
        ui_kit::button_kit(
            kit,
            touch,
            size,
            move || {
                question.with(|q| {
                    q.as_ref()
                        .map_or_else(|| answer_button(which, None), |q| q.button(which))
                })
            },
            move || question.with(|q| q.as_ref().map(|q| q.focus)) == Some(which),
            move || answer(ui, which),
        )
    };
    ui_kit::dialog_card_kit(kit, size, 560.0)
        .test_id("game-check")
        .role(AccessibilityRole::Dialog)
        .label(move || {
            trf(
                "Is this {game}?",
                &[("game", (&field(|q| q.title.clone())()).into())],
            )
        })
        .absolute()
        .right(move || px(safe_area().right.0 + size.of(24.0)))
        .bottom(move || px(safe_area().bottom.0 + size.of(24.0)))
        .pointer_events(PointerEvents::Auto)
        .child(
            ui_kit::caption(size, move || {
                format!(
                    "{} · {}",
                    field(|q| q.channel.clone())(),
                    tr("Not verified")
                )
            })
            .text_size(move || tv_hint_size(size.text_px(16.0))),
        )
        .child(ui_kit::question(size, move || {
            trf(
                "Is this {game}?",
                &[("game", (&field(|q| q.title.clone())()).into())],
            )
        }))
        .child(
            ui_kit::body(size, move || {
                question.with(|q| {
                    q.as_ref()
                        .map(|q| question_reason(q, noun.get()))
                        .unwrap_or_default()
                })
            })
            .text_size(move || tv_hint_size(size.text_px(18.0)))
            .text_color(rgb(LIST_TEXT)),
        )
        .child(
            ui_kit::body(size, move || {
                save_answer(noun.get(), crate::kit::scale::tv())
            })
            .text_size(move || tv_hint_size(size.text_px(18.0)))
            .text_color(rgb(LIST_TEXT)),
        )
        .child(
            view()
                .test_id("game-check-buttons")
                .mt(move || size.px(8.0))
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(10.0))
                .child(button(Answer::Later).test_id("game-check-later"))
                .child(button(Answer::Yes).test_id("game-check-yes"))
                .child(button(Answer::No).test_id("game-check-no")),
        )
}

fn question_reason(question: &Question, noun: GameNoun) -> String {
    if noun == GameNoun::Match {
        if let Some(at) = question.early_start {
            let time = crate::kit::clock::time_only(at);
            return trf(
                "The guide lists this match from {time}, before kickoff.",
                &[("time", time.as_str().into())],
            );
        }
        if question.listing.is_none() {
            return tr(if question.guide_candidate {
                "The guide does not verify this match."
            } else {
                "This channel's guide doesn't name the match."
            })
            .to_owned();
        }
    }
    question.reason()
}

fn save_answer(noun: GameNoun, tv: bool) -> &'static str {
    tr(match (noun, tv) {
        (GameNoun::Game, true) => {
            "Yes saves this channel for this game on this TV. You can undo it."
        }
        (GameNoun::Game, false) => {
            "Yes saves this channel for this game on this device. You can undo it."
        }
        (GameNoun::Match, true) => {
            "Yes saves this channel for this match on this TV. You can undo it."
        }
        (GameNoun::Match, false) => {
            "Yes saves this channel for this match on this device. You can undo it."
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::i18n::in_language;

    #[test]
    fn the_question_uses_match_copy_and_preserves_the_generic_copy() {
        let question = Question {
            title: "Generated Bayview – Red Valley".into(),
            channel: "Local B".into(),
            listing: None,
            early_start: None,
            guide_candidate: true,
            next: None,
            focus: Answer::Later,
        };
        for (locale, noun, reason, answer) in [
            (
                "en",
                GameNoun::Match,
                "The guide does not verify this match.",
                "Yes saves this channel for this match on this device. You can undo it.",
            ),
            (
                "en",
                GameNoun::Game,
                "The guide does not verify this game.",
                "Yes saves this channel for this game on this device. You can undo it.",
            ),
            (
                "fr",
                GameNoun::Match,
                "Le guide ne confirme pas ce match.",
                "Si vous choisissez Oui, cette chaîne sera enregistrée pour ce match sur cet appareil. Vous pouvez annuler ce choix.",
            ),
            (
                "fr",
                GameNoun::Game,
                "Le guide ne confirme pas ce match.",
                "Si vous choisissez Oui, cette chaîne sera enregistrée pour ce match sur cet appareil. Vous pouvez annuler ce choix.",
            ),
        ] {
            in_language(locale, || {
                assert_eq!(
                    question_reason(&question, noun),
                    reason,
                    "{locale}/{noun:?}"
                );
                assert_eq!(save_answer(noun, false), answer, "{locale}/{noun:?}");
            });
        }
    }
}
