//! The in-app prompt used before and after a native installer handoff.
use std::cell::Cell;

use futures_channel::oneshot;

use super::{Action, Rc, Scale, UpdateUi, modal, tr, ui_kit, update_owner_live};
use crate::{
    ChromeUi,
    host::updates::{Prompt, PromptAction},
    theme::Theme,
};
use nsh_core::prelude::*;

pub(super) struct Pending {
    prompt: Prompt,
    reply: Cell<Option<oneshot::Sender<Option<&'static str>>>>,
}

struct Mounted {
    owner: Owner,
    prompt: Signal<Option<Rc<Pending>>>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        if update_owner_live(self.owner) {
            self.prompt.try_set(None);
        }
    }
}

pub(super) async fn ask(state: UpdateUi, owner: Owner, prompt: Prompt) -> Option<&'static str> {
    if state.prompt.with_untracked(Option::is_some) {
        return None;
    }
    let (send, reply) = oneshot::channel();
    let _mounted = Mounted {
        owner,
        prompt: state.prompt,
    };
    batch(move || {
        state.prompt_focus.set(0);
        state.prompt_scroll.reset();
        state.prompt.set(Some(Rc::new(Pending {
            prompt,
            reply: Cell::new(Some(send)),
        })));
    });
    reply.await.ok().flatten()
}

impl Pending {
    pub(super) fn respond(&self, answer: Option<&'static str>) {
        if let Some(send) = self.reply.take() {
            let _ = send.send(answer);
        }
    }

    fn show_dismiss(&self, chrome: ChromeUi) -> bool {
        self.prompt.dismiss != "Close" || chrome.back_controls()
    }

    fn activate(&self, at: usize) {
        match self.prompt.actions.get(at) {
            Some(PromptAction::Answer { id, .. }) => self.respond(Some(id)),
            Some(PromptAction::CopyCommand(command)) => {
                set_clipboard(command.clone());
                crate::kit::toast::notify(tr("Copied install command."));
            }
            None => self.respond(None),
        }
    }

    pub(super) fn key(&self, state: UpdateUi, chrome: ChromeUi, action: Action) {
        let count = self.prompt.actions.len() + usize::from(self.show_dismiss(chrome));
        let at = state
            .prompt_focus
            .get_untracked()
            .min(count.saturating_sub(1));
        match action {
            Action::MoveLeft => state.prompt_focus.set(at.saturating_sub(1)),
            Action::MoveRight => state
                .prompt_focus
                .set((at + 1).min(count.saturating_sub(1))),
            Action::MoveUp => state.prompt_scroll.scroll_by(-160.0),
            Action::MoveDown => state.prompt_scroll.scroll_by(160.0),
            Action::Select if count > 0 => self.activate(at),
            Action::Back | Action::ShowMenu => self.respond(None),
            _ => {}
        }
    }

    pub(super) fn view(
        self: Rc<Self>,
        state: UpdateUi,
        chrome: ChromeUi,
        theme: Signal<Theme>,
        covered: impl Fn() -> bool + Copy + 'static,
    ) -> View {
        let size = Scale::new();
        let dialog_ref = element_ref();
        effect(move || {
            if !covered() && screen_reader() {
                drop(request_animation_frame(move |_| {
                    dialog_ref.set_accessibility_focus()
                }));
            }
        });
        let actions = self.prompt.actions.iter().enumerate().map(|(at, action)| {
            let label = match action {
                PromptAction::Answer { label, .. } => *label,
                PromptAction::CopyCommand(_) => iptv_core::message::key("Copy command"),
            };
            let prompt = Rc::clone(&self);
            ui_kit::button_on(
                chrome,
                size,
                move || tr(label),
                move || state.prompt_focus.get() == at,
                move || {
                    prompt.activate(at);
                },
            )
        });
        let dismiss = Rc::clone(&self);
        let dismiss_at = self.prompt.actions.len();
        effect(move || {
            if !dismiss.show_dismiss(chrome) && state.prompt_focus.get() >= dismiss_at {
                state.prompt_focus.set(dismiss_at.saturating_sub(1));
            }
        });
        let dismiss = Rc::clone(&self);
        let title = self.prompt.title;
        let card = ui_kit::card_on(theme, size, 680.0)
            .max_w(percentage(1.0))
            .max_h(percentage(1.0))
            .test_id("app-update-prompt")
            .element_ref(&dialog_ref)
            .role(AccessibilityRole::AlertDialog)
            .label(move || tr(title))
            .accessibility_elements_hidden(covered)
            .items_center()
            .child(
                ui_kit::question(size, move || tr(title))
                    .w_full()
                    .text_center(),
            )
            .child(
                state
                    .prompt_scroll
                    .view()
                    .w_full()
                    .max_h(move || px(crate::kit::viewport::size().height.0 * 0.45))
                    .test_id("app-update-prompt-description")
                    .child(
                        ui_kit::body(size, self.prompt.description.clone())
                            .w_full()
                            .text_center(),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .justify_center()
                    .gap(move || size.px(12.0))
                    .children(actions)
                    .child(when(
                        move || dismiss.show_dismiss(chrome),
                        move || {
                            let label = self.prompt.dismiss;
                            let prompt = Rc::clone(&self);
                            ui_kit::button_on(
                                chrome,
                                size,
                                move || tr(label),
                                move || state.prompt_focus.get() == dismiss_at,
                                move || prompt.respond(None),
                            )
                        },
                    )),
            );
        modal(size, card)
    }
}
