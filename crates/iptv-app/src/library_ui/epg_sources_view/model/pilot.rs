//! Versioned display projection for the Guide Sources mixed-screens panel.
//!
//! Only ordinary localized copy, masked source origins, status text, and typed
//! action indices cross into TSX. Raw XMLTV links, credentials, `FeedId`,
//! `SourceId`, and native text-editor drafts stay in Rust.

use iptv_presentation::library::epg_sources::{Act, Layer};
use nsh_core::prelude::*;

use super::super::{hint_for, time_label, words};
use super::{Action, Model};
use crate::kit::guide_source::{LinkDisplay, title_with};
use crate::kit::i18n::{tr, trf};

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: GuideSourcesFrame,
    actions: Vec<Action>,
    interactive: bool,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        if !self.interactive {
            return None;
        }
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideSourcesActionItem {
    pub id: String,
    pub title: String,
    pub focused: bool,
    pub destructive: bool,
    pub action: u32,
    pub step_down: u32,
    pub step_up: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideSourcesFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub header_hidden: bool,
    pub title: String,
    pub hint: String,
    pub notice: String,
    pub close_label: String,
    pub close: u32,
    pub modal_kind: String,
    pub modal_title: String,
    pub modal_subtitle: String,
    pub modal_status: String,
    pub modal_body: String,
    pub dismiss: u32,
    pub actions: Vec<GuideSourcesActionItem>,
}

impl Model {
    pub(crate) fn paint_focus(self, frame: &mut GuideSourcesFrame) {
        if !frame.open || self.keys_shown.get() {
            return;
        }
        // Pointer help is common to all layers.
        frame.hint = hint_for(false, Layer::List).to_owned();
        for item in &mut frame.actions {
            item.focused = false;
        }
    }

    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let store = self.store;
        let Some(view) = store.view() else {
            return Projection::default();
        };
        let interactive = self.interactive();
        let back_controls = self.back_controls.get();

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("guide sources action count fits in u32")
        };

        let header_hidden = !interactive || view.layer != Layer::List;
        let (close_label, close) = if back_controls && !header_hidden {
            (tr("Close").to_owned(), register(Action::Close))
        } else {
            (String::new(), 0)
        };

        let title = view.playlist_name.as_deref().map_or_else(
            || tr("Guide data").to_owned(),
            |name| trf("Guide data · {playlist}", &[("playlist", name.into())]),
        );
        let hint = hint_for(true, view.layer).to_owned();
        let notice = view
            .notice
            .map(|n| words::notice(n).to_owned())
            .unwrap_or_default();

        let mut frame = GuideSourcesFrame {
            open: true,
            header_hidden,
            title,
            hint,
            notice,
            close_label,
            close,
            ..GuideSourcesFrame::default()
        };

        if !interactive {
            return Projection {
                frame,
                actions,
                interactive,
            };
        }

        match view.layer {
            Layer::Actions { feed, focus } => {
                if let Some((line, acts)) = store.line_and_acts(feed) {
                    frame.modal_kind = "actions".to_owned();
                    frame.modal_title = title_with(&line.source, LinkDisplay::OriginOnly);
                    frame.modal_subtitle =
                        words::origin_with(&line.source, LinkDisplay::OriginOnly);
                    let now = store.wall_unix();
                    frame.modal_status = words::status(&line, |at| time_label(store, now, at)).0;
                    frame.dismiss = register(Action::DismissSheet);
                    for act in acts {
                        let action = register(Action::Act(feed, act));
                        let (step_down, step_up) = if act == Act::Shift {
                            (
                                register(Action::Shift(feed, -1)),
                                register(Action::Shift(feed, 1)),
                            )
                        } else {
                            (0, 0)
                        };
                        frame.actions.push(GuideSourcesActionItem {
                            id: format!("guide-source-act-{action}"),
                            title: words::act(act, &line.source),
                            focused: act == focus,
                            destructive: act == Act::Remove,
                            action,
                            step_down,
                            step_up,
                        });
                    }
                }
            }
            Layer::Confirm { feed, remove } => {
                if let Some((line, _)) = store.line_and_acts(feed) {
                    let display_name = title_with(&line.source, LinkDisplay::OriginOnly);
                    frame.modal_kind = "confirm".to_owned();
                    frame.modal_title =
                        trf("Remove “{name}”?", &[("name", (&display_name).into())]);
                    frame.modal_body = trf(
                        "“{name}” will no longer be downloaded. \
                         Its programs go away at the next guide update.",
                        &[("name", (&display_name).into())],
                    );
                    frame.dismiss = register(Action::DismissSheet);
                    let keep_action = register(Action::ConfirmRemove(feed, false));
                    frame.actions.push(GuideSourcesActionItem {
                        id: "guide-source-confirm-keep".to_owned(),
                        title: tr("Keep it").to_owned(),
                        focused: !remove,
                        destructive: false,
                        action: keep_action,
                        step_down: 0,
                        step_up: 0,
                    });
                    let remove_action = register(Action::ConfirmRemove(feed, true));
                    frame.actions.push(GuideSourcesActionItem {
                        id: "guide-source-confirm-remove".to_owned(),
                        title: tr("Remove").to_owned(),
                        focused: remove,
                        destructive: true,
                        action: remove_action,
                        step_down: 0,
                        step_up: 0,
                    });
                }
            }
            Layer::Clear { confirm } => {
                let name = view.playlist_name.unwrap_or_default();
                frame.modal_kind = "clear".to_owned();
                frame.modal_title = trf(
                    "Delete guide data for “{playlist}”?",
                    &[("playlist", (&name).into())],
                );
                frame.modal_body = super::super::clear_message().to_owned();
                frame.dismiss = register(Action::DismissSheet);
                let cancel_action = register(Action::ConfirmClear(false));
                frame.actions.push(GuideSourcesActionItem {
                    id: "guide-source-clear-cancel".to_owned(),
                    title: tr("Cancel").to_owned(),
                    focused: !confirm,
                    destructive: false,
                    action: cancel_action,
                    step_down: 0,
                    step_up: 0,
                });
                let delete_action = register(Action::ConfirmClear(true));
                frame.actions.push(GuideSourcesActionItem {
                    id: "guide-source-clear-delete".to_owned(),
                    title: tr("Delete").to_owned(),
                    focused: confirm,
                    destructive: true,
                    action: delete_action,
                    step_down: 0,
                    step_up: 0,
                });
            }
            Layer::List | Layer::Reuse { .. } => {}
        }

        Projection {
            frame,
            actions,
            interactive,
        }
    }
}
