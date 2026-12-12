//! The "Is this…?" card over a game on a channel nobody verified
//! (Sports), and the small "not verified" tag that stays in the corner
//! once it hides. `root::sports_watch` holds what they show and does what
//! their buttons say; the card takes the arrows and OK while it shows
//! (`shell::input`), with **Not sure yet** focused, so a stray OK saves
//! nothing.

use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::{Scale, tv_hint_size};
use crate::kit::ui_kit;
use crate::root::sports_watch::{Answer, Question, answer, question, unverified_tag};
use crate::theme::{LIST_TEXT, RADIUS};
use crate::tint;

/// The card and tag over the video. The desktop play bar steps aside while
/// the question is visible so the answer row stays reachable by pointer.
pub(crate) fn layer(ui: Owner, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let question = computed(move || question(ui));
    let tag = computed(move || unverified_tag(ui));
    let size = Scale::new();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || tag.with(Option::is_some),
            move || {
                text(move || {
                    tag.get()
                        .map(|channel| format!("{channel} · {}", tr("Not verified")))
                        .unwrap_or_default()
                })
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
    let button = move |which: Answer, label: fn(Option<String>) -> String| {
        ui_kit::button_kit(
            kit,
            touch,
            size,
            move || label(question.with(|q| q.as_ref().and_then(|q| q.next.clone()))),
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
                format!("{} · {}", field(|q| q.channel.clone())(), tr("Not verified"))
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
                question.with(|q| match q.as_ref().and_then(|q| q.listing.as_ref()) {
                    Some(listing) => trf(
                        "This channel's guide says only “{listing}”. Your answer lists the game on this channel, on this TV only.",
                        &[("listing", listing.into())],
                    ),
                    None => tr(
                        "This channel's guide doesn't name the game. Your answer lists the game on this channel, on this TV only.",
                    )
                    .to_owned(),
                })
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
                .child(
                    button(Answer::Later, |_| tr("Not sure yet").to_owned())
                        .test_id("game-check-later"),
                )
                .child(
                    button(Answer::Yes, |_| tr("Yes, keep watching").to_owned())
                        .test_id("game-check-yes"),
                )
                .child(
                    button(Answer::No, |next| match next {
                        Some(next) => trf("No, try {channel}", &[("channel", (&next).into())]),
                        None => tr("No, it isn't").to_owned(),
                    })
                    .test_id("game-check-no"),
                ),
        )
}
