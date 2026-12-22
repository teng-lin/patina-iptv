//! Sports questions use the same presentation data for native and mixed bodies.

use std::rc::Rc;

use iptv_core::sports::WatchOption;
use nsh_core::prelude::*;

use super::{control, secondary, title};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::{i18n::tr, scale::Scale, sports_words::StartWording, ui_kit};
use crate::stores::sports::{ConsentOpening, Pane, PlaybackIntent, SportsStore};
use crate::theme::RADIUS;

#[derive(Clone, Debug)]
pub(crate) enum Question {
    Watch(Rc<WatchOption>),
    Consent(ConsentOpening),
}

impl PartialEq for Question {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Watch(a), Self::Watch(b)) => Rc::ptr_eq(a, b),
            (Self::Consent(a), Self::Consent(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Question {}

impl Question {
    pub(super) fn answer(&self, store: SportsStore, action: usize) -> bool {
        match (self, action) {
            (Self::Watch(opening), 0) => {
                store.answer_watch(opening, Some(PlaybackIntent::StartOver))
            }
            (Self::Watch(opening), 1) => store.answer_watch(opening, Some(PlaybackIntent::Live)),
            (Self::Watch(opening), 2) => store.answer_watch(opening, None),
            (Self::Consent(opening), 0 | 1) => store.answer_fixture_consent(opening, action == 1),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(super) struct Prompt {
    pub(super) question: Question,
    pub(super) title: String,
    pub(super) focused: usize,
}

impl Prompt {
    pub(super) fn read(store: SportsStore) -> Option<Self> {
        let (question, focused, title) = match store.pane() {
            Pane::StartOver(option, at, _, title) => (Question::Watch(option), at, title),
            Pane::FixtureConsent(opening, at) => (
                Question::Consent(opening),
                at,
                if store.fixtures().espn {
                    tr("Enable fixture data from ESPN?")
                } else {
                    tr("Enable sports fixture data?")
                }
                .to_owned(),
            ),
            _ => return None,
        };
        Some(Self {
            question,
            focused,
            title,
        })
    }

    pub(super) fn watch(&self) -> bool {
        matches!(self.question, Question::Watch(_))
    }

    pub(super) fn message(&self) -> &'static str {
        if self.watch() {
            tr("How would you like to watch?")
        } else {
            tr("Sports schedules and scores use league and date queries.")
        }
    }

    pub(super) fn label(&self, store: SportsStore, index: usize) -> String {
        match (&self.question, index) {
            (Question::Watch(option), 0) => StartWording::for_replay(
                store.event(&option.event).as_ref(),
                option.airing,
                store.now(),
            )
            .replay(),
            (Question::Watch(_), 1) => tr("Watch live"),
            (Question::Watch(_), _) => tr("Back"),
            (Question::Consent(_), 0) => tr("Cancel"),
            (Question::Consent(_), _) => tr("Enable fixture data"),
        }
        .to_owned()
    }

    fn native(
        self,
        store: SportsStore,
        touch: TouchHook,
        size: Scale,
        covered: impl Fn() -> bool + Copy + 'static,
    ) -> View {
        let watch = self.watch();
        let button = |index| {
            let prompt = self.clone();
            let question = self.question.clone();
            let focused = self.focused == index;
            control(
                size,
                touch,
                move || prompt.label(store, index),
                move || focused,
                move || {
                    if !covered() {
                        question.answer(store, index);
                    }
                },
            )
        };
        let mut row = view().flex_row().flex_wrap().gap(move || size.px(8.0));
        if watch {
            row = row.test_id("sports-start-over");
        }
        let heading = title(size, {
            let value = self.title.clone();
            move || value.clone()
        });
        let heading = if watch {
            heading.number_of_lines(4).test_id("sports-details-title")
        } else {
            heading
        };
        let message = self.message();
        view()
            .gap(move || size.px(if watch { 8.0 } else { 10.0 }))
            .child(heading)
            .child(secondary(size, move || message.to_owned()))
            .child(row.child(button(0)).child(button(1)))
            .child(watch.then(|| button(2)))
    }
}

pub(super) fn layer(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mounted: Option<super::MountedRenderers>,
) -> View {
    // The renderer is selected inside the one native frame used by both paths.
    let watch = computed(move || matches!(store.pane(), Pane::StartOver(..)));
    ui_kit::confirmation_frame(170)
        .test_id("sports-dialog")
        .child(dynamic(move || {
            let card = if watch.get() {
                ui_kit::dialog_card_kit(kit, size, 540.0).test_id("sports-details")
            } else {
                view()
                    .test_id("sports-fixture-consent")
                    .w(move || {
                        percentage(if crate::kit::layout::sports_agenda() {
                            0.94
                        } else {
                            0.68
                        })
                    })
                    .max_w(px(760.0))
                    .rounded(px(RADIUS))
                    .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
                    .p(move || size.px(22.0))
            };
            #[cfg(feature = "mixed-screens")]
            if let Some(mounted) = mounted
                && let Some(render) = mounted.renderers.header.get()
            {
                return Some(card.child(dynamic(move || {
                    let frame = mounted.frame.get();
                    frame.dialog.as_ref()?;
                    Some(render.render(
                        format!("sports-dialog:{}:{}", frame.surface, frame.mount),
                        frame,
                    ))
                })));
            }
            Some(card.child(dynamic(move || {
                Prompt::read(store).map(|prompt| prompt.native(store, touch, size, covered))
            })))
        }))
}
