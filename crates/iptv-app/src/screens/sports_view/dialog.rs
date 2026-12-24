//! Sports questions use the same presentation data for native and mixed bodies.

use nsh_core::prelude::*;

use super::{control, secondary, title};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::{i18n::tr, scale::Scale, ui_kit};
use crate::stores::sports::{ConsentOpening, Pane, SportsStore};
use crate::theme::RADIUS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Question(ConsentOpening);

impl Question {
    pub(super) fn answer(&self, store: SportsStore, action: usize) -> bool {
        action < 2 && store.answer_fixture_consent(&self.0, action == 1)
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
            Pane::FixtureConsent(opening, at) => (
                Question(opening),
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

    pub(super) fn message(&self) -> &'static str {
        tr("Sports schedules and scores use league and date queries.")
    }

    pub(super) fn label(&self, index: usize) -> String {
        tr(if index == 0 {
            "Cancel"
        } else {
            "Enable fixture data"
        })
        .to_owned()
    }

    fn native(
        self,
        store: SportsStore,
        touch: TouchHook,
        size: Scale,
        covered: impl Fn() -> bool + Copy + 'static,
    ) -> View {
        let button = |index| {
            let prompt = self.clone();
            let question = self.question.clone();
            let focused = self.focused == index;
            control(
                size,
                touch,
                move || prompt.label(index),
                move || focused,
                move || {
                    if !covered() {
                        question.answer(store, index);
                    }
                },
            )
        };
        let row = view().flex_row().flex_wrap().gap(move || size.px(8.0));
        let heading = title(size, {
            let value = self.title.clone();
            move || value.clone()
        });
        let message = self.message();
        view()
            .gap(move || size.px(10.0))
            .child(heading)
            .child(secondary(size, move || message.to_owned()))
            .child(row.child(button(0)).child(button(1)))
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
    ui_kit::confirmation_frame(170)
        .test_id("sports-dialog")
        .child(dynamic(move || {
            let card = view()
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
                .p(move || size.px(22.0));
            #[cfg(feature = "mixed-screens")]
            if let Some(mounted) = mounted
                && let Some(render) = mounted.renderers.dialog()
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
