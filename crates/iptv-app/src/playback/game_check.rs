//! The "Is this…?" card over a game on a channel nobody verified.
//! Not sure yet is focused when it opens, so a stray OK saves nothing.

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::{Scale, tv_hint_size};
use crate::kit::ui_kit;
use crate::root::sports_watch::{Answer, Question, answer, answer_button, question};
use crate::theme::LIST_TEXT;

const MARGIN: f32 = 24.0;
const CARD_WIDTH: f32 = 660.0;

/// The card switches all three answers to rows together when space is tight.
pub(crate) fn stacked(scale: f32) -> bool {
    crate::kit::layout::sports_agenda()
        || available_width(scale) < CARD_WIDTH * scale * crate::wiring::settings::text_factor()
}

fn available_width(scale: f32) -> f32 {
    let safe = safe_area();
    (crate::kit::viewport::size().width.0 - safe.left.0 - safe.right.0 - 2.0 * MARGIN * scale)
        .max(0.0)
}

pub(crate) fn layer(ui: Owner, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let question = computed(move || question(ui));
    let size = Scale::new();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || question.with(Option::is_some),
            move || card(ui, question, kit, touch, size),
        ))
}

fn card(
    ui: Owner,
    question: Memo<Option<Question>>,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> View {
    let field = move |read: fn(&Question) -> String| {
        move || question.with(|q| q.as_ref().map(read).unwrap_or_default())
    };
    let stacked = move || stacked(size.get());
    let button = move |which: Answer| {
        ui_kit::button_kit(
            kit,
            touch,
            size,
            move || {
                question.with(|q| answer_button(which, q.as_ref().and_then(|q| q.next.as_deref())))
            },
            move || question.with(|q| q.as_ref().map(|q| q.focus)) == Some(which),
            move || answer(ui, which),
        )
        .flex_shrink(1.0)
    };
    ui_kit::dialog_card_kit(kit, size, CARD_WIDTH)
        .w(move || px(size.text_scaled(CARD_WIDTH)))
        .max_w(move || px(available_width(size.get())))
        .test_id("game-check")
        .role(AccessibilityRole::Dialog)
        .label(move || {
            trf(
                "Is this {game}?",
                &[("game", (&field(|q| q.title.clone())()).into())],
            )
        })
        .absolute()
        .right(move || px(safe_area().right.0 + size.of(MARGIN)))
        .bottom(move || px(safe_area().bottom.0 + size.of(MARGIN)))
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
            ui_kit::body(size, field(|q| q.explanation.clone()))
                .test_id("game-check-explanation")
                .text_size(move || tv_hint_size(size.text_px(18.0)))
                .text_color(rgb(LIST_TEXT)),
        )
        .child(when(
            move || question.with(|q| q.as_ref().is_some_and(|q| q.listing.is_some())),
            move || {
                ui_kit::caption(size, field(|q| q.listing.clone().unwrap_or_default()))
                    .test_id("game-check-listing")
                    .text_size(move || tv_hint_size(size.text_px(16.0)))
            },
        ))
        .child(
            ui_kit::body(size, || {
                if crate::kit::scale::tv() {
                    tr("Yes saves this channel for this game on this TV. You can undo it.")
                } else {
                    tr("Yes saves this channel for this game on this device. You can undo it.")
                }
            })
            .text_size(move || tv_hint_size(size.text_px(18.0)))
            .text_color(rgb(LIST_TEXT)),
        )
        .child(dynamic(move || {
            let buttons = if stacked() {
                view().flex_col()
            } else {
                view().flex_row()
            };
            buttons
                .test_id("game-check-buttons")
                .mt(move || size.px(8.0))
                .gap(move || size.px(10.0))
                .child(button(Answer::Later).test_id("game-check-later"))
                .child(button(Answer::Yes).test_id("game-check-yes"))
                .child(button(Answer::No).test_id("game-check-no"))
        }))
}
