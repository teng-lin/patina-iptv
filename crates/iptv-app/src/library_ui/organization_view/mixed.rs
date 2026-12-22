//! Versioned organization chrome. Native rows and the store own the list and its edits.
use super::{
    label, name_placeholder, order_choice_label, reorder_hint_for, screen_caption, screen_title,
    sort_sheet_title,
};
use crate::kit::{
    facts::Kit, fonts, i18n::tr, organization_words::sort_label, scale::Scale, ui_kit,
};
use crate::stores::organization::{OrganizationStore, block_reading, is_contents_hidden};
use iptv_core::organization::BlockReading;
use iptv_library::OrganizationScope as Kind;
use iptv_presentation::organization::{Action as Edit, LEAVE_CHOICES, Mode, Placement, Scope};
use iptv_presentation::reorder::LeaveChoice;
use nsh_core::prelude::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: OrganizationStore,
    covered: Memo<bool>,
    layout: Memo<Layout>,
    keys_shown: Memo<bool>,
}

#[derive(Clone, Default, PartialEq)]
struct Layout {
    scale: f32,
    title_size: f32,
    caption_size: f32,
    button_size: f32,
    back_controls: bool,
    panel_bg: String,
    alt_bg: String,
    accent: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Back,
    Edit(Edit),
    Bulk(bool),
    Order(LeaveChoice),
    SaveOrder,
    SaveName,
    CancelName,
}

// Identities stay on the Rust side. An identical label can refer to a different
// item, bulk target set, or reorder draft after a refresh or drag.
#[derive(Clone, PartialEq)]
struct Identity {
    opening: u64,
    scope: Option<Scope>,
    placement: Placement,
    focus: Option<String>,
    selected: BTreeSet<String>,
    order: Option<(Vec<String>, Vec<String>)>,
    dragging: bool,
    bulk_items: Vec<(String, bool)>,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: OrganizationFrame,
    actions: Vec<Action>,
    identity: Option<Identity>,
}

impl Projection {
    pub(crate) fn resolve(
        &self,
        action: u32,
        input: String,
        edited: bool,
    ) -> Option<impl FnOnce(Model) + use<>> {
        let action = *self.actions.get(action.checked_sub(1)? as usize)?;
        Some(move |model: Model| match action {
            Action::Back => {
                model.store.back();
            }
            Action::Edit(edit) => model.store.perform(edit),
            Action::Bulk(confirm) => model.store.resolve_bulk_visibility(confirm),
            Action::Order(choice) => model.store.resolve_order(choice),
            Action::SaveOrder => model.store.save_order(),
            Action::SaveName => {
                if edited {
                    model.store.set_text(&input);
                }
                model.store.commit_text();
            }
            Action::CancelName => model.store.cancel_text(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct OrganizationControl {
    pub label: String,
    pub action: u32,
    pub focused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct OrganizationFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub placement: String,
    pub title: String,
    pub caption: String,
    pub scope: String,
    pub empty: String,
    pub visibility: String,
    pub close: Option<OrganizationControl>,
    pub controls: Vec<OrganizationControl>,
    pub modal: String,
    pub modal_title: String,
    pub choices: Vec<OrganizationControl>,
    pub dismiss: u32,
    pub initial: String,
    pub name_generation: String,
    pub placeholder: String,
    pub name_save: Option<OrganizationControl>,
    pub name_cancel: Option<OrganizationControl>,
    pub commit_request: u32,
    pub panel_bg: String,
    pub alt_bg: String,
    pub accent: String,
    pub scale: f32,
    pub title_size: f32,
    pub caption_size: f32,
    pub button_size: f32,
}

impl Model {
    pub(crate) fn new(
        store: OrganizationStore,
        covered: Memo<bool>,
        kit: Kit,
        size: Scale,
    ) -> Self {
        let layout = computed(move || {
            let (panel_bg, alt_bg, accent) = kit.with_theme(|theme| {
                (
                    format!("#{:06X}", theme.background.panel),
                    format!("#{:06X}", theme.background.alt),
                    format!("#{:06X}", theme.accent.light),
                )
            });
            Layout {
                scale: size.get(),
                title_size: size.text_px(fonts::TITLE).0,
                caption_size: size.text_px(fonts::CAPTION).0,
                button_size: size.text_px(ui_kit::BUTTON).0,
                back_controls: kit.back_controls(),
                panel_bg,
                alt_bg,
                accent,
            }
        });
        Self {
            store,
            covered,
            layout,
            keys_shown: computed(move || kit.keys_shown()),
        }
    }

    #[cfg(test)]
    pub(crate) fn test(store: OrganizationStore, covered: Memo<bool>) -> Self {
        Self {
            store,
            covered,
            layout: computed(|| Layout {
                scale: 1.0,
                back_controls: true,
                ..Layout::default()
            }),
            keys_shown: computed(|| true),
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open() && !self.covered.get()
    }

    pub(crate) fn paint_focus(self, frame: &mut OrganizationFrame) {
        if self.keys_shown.get() {
            return;
        }
        let reorder_hint = reorder_hint_for(self.store, false);
        if !reorder_hint.is_empty() {
            frame.caption = reorder_hint.to_owned();
        }
        for choice in &mut frame.choices {
            choice.focused = false;
        }
    }

    pub(crate) fn project(self) -> Projection {
        let meta = self.store.view_meta();
        let layout = self.layout.get();
        self.store
            .read_screen(|s| {
                let mut actions = Vec::new();
                let mut register = |action| {
                    if s.saving {
                        return 0;
                    }
                    actions.push(action);
                    u32::try_from(actions.len()).expect("organization action count fits u32")
                };
                let mut control = |action, title: &str, focused| OrganizationControl {
                    label: title.to_owned(),
                    action: register(action),
                    focused,
                };
                let screen = s.placement == Placement::Screen;
                let panel = matches!(s.placement, Placement::Panel(_));
                let inline = matches!(s.placement, Placement::Groups | Placement::Guide { .. });
                let reordering = s.editor.reorder.is_some();
                let confirming = s
                    .editor
                    .reorder
                    .as_ref()
                    .is_some_and(|order| order.is_confirming());
                let hidden = is_contents_hidden(s);
                let mut frame = OrganizationFrame {
                    placement: if screen {
                        "screen"
                    } else if panel {
                        "panel"
                    } else if inline {
                        "inline"
                    } else {
                        "modal"
                    }
                    .into(),
                    title: screen_title(s).into(),
                    caption: if reordering {
                        reorder_hint_for(self.store, true)
                    } else if screen {
                        screen_caption(s)
                    } else {
                        ""
                    }
                    .into(),
                    scope: meta.panel_scope_name.clone(),
                    empty: if screen && s.editor.items.is_empty() {
                        tr("This playlist has no items to organize.").into()
                    } else {
                        String::new()
                    },
                    visibility: if screen && s.editor.mode == Mode::Visibility {
                        tr("Show in guide").into()
                    } else {
                        String::new()
                    },
                    scale: layout.scale,
                    title_size: layout.title_size,
                    caption_size: layout.caption_size,
                    button_size: layout.button_size,
                    panel_bg: layout.panel_bg.clone(),
                    alt_bg: layout.alt_bg.clone(),
                    accent: layout.accent.clone(),
                    ..OrganizationFrame::default()
                };

                if !hidden {
                    if screen && layout.back_controls {
                        frame.close = Some(control(Action::Back, tr("Close"), false));
                    }
                    if screen && s.editor.mode == Mode::Visibility {
                        frame.controls.push(control(
                            Action::Edit(Edit::ShowAll),
                            tr("Show all"),
                            false,
                        ));
                        frame.controls.push(control(
                            Action::Edit(Edit::HideAll),
                            tr("Hide all"),
                            false,
                        ));
                    }
                    if reordering && meta.drag_editing {
                        if inline && meta.is_top_overlay && !s.dragging && !s.saving {
                            frame.controls.push(control(
                                Action::Back,
                                if s.saved_playlist_positions.is_some() {
                                    tr("Close")
                                } else {
                                    tr("Cancel")
                                },
                                false,
                            ));
                            frame
                                .controls
                                .push(control(Action::SaveOrder, tr("Save"), false));
                        } else if screen || panel {
                            if panel {
                                frame
                                    .controls
                                    .push(control(Action::Back, tr("Close"), false));
                            }
                            frame
                                .controls
                                .push(control(Action::SaveOrder, tr("Done"), false));
                        }
                    }
                }
                let dismiss = if let Some(text) = &s.editor.text {
                    frame.modal = "name".into();
                    frame.modal_title = tr("Display name").into();
                    frame.initial = text.clone();
                    frame.name_generation = meta.opening.to_string();
                    frame.placeholder = name_placeholder(&s.placement).into();
                    frame.name_save = Some(control(Action::SaveName, tr("Done"), false));
                    frame.name_cancel = Some(control(Action::CancelName, tr("Cancel"), false));
                    Some(Action::CancelName)
                } else if s.editor.sort_focus.is_some() {
                    frame.modal = "sort".into();
                    frame.modal_title = sort_sheet_title(s).into();
                    for &sort in s.editor.sorts() {
                        let name = if s.editor.sort == sort {
                            format!("✓ {}", sort_label(sort))
                        } else {
                            sort_label(sort).to_owned()
                        };
                        frame.choices.push(control(
                            Action::Edit(Edit::Sort(sort)),
                            &name,
                            s.editor.sort_focus == Some(sort),
                        ));
                    }
                    Some(Action::Back)
                } else if let Some((edit, focused)) = s.bulk_visibility {
                    frame.modal = "bulk".into();
                    frame.modal_title = if edit == Edit::HideAll {
                        tr("Hide all")
                    } else {
                        tr("Show all")
                    }
                    .into();
                    for confirm in [false, true] {
                        frame.choices.push(control(
                            Action::Bulk(confirm),
                            if confirm { tr("Confirm") } else { tr("Cancel") },
                            focused == confirm,
                        ));
                    }
                    Some(Action::Back)
                } else if s.editor.action.is_some() {
                    if let Some(item) = s.editor.focused() {
                        frame.modal = "actions".into();
                        frame.modal_title = item.name.clone();
                        let reading = block_reading(s, &item.id);
                        for &edit in s.editor.actions() {
                            let title =
                                if reading == BlockReading::ByGroup && edit == Edit::Blocking {
                                    tr("Blocked by group")
                                } else {
                                    label(
                                        edit,
                                        item.hidden,
                                        reading != BlockReading::Unblocked,
                                        s.kind() == Some(&Kind::Groups),
                                    )
                                };
                            frame.choices.push(control(
                                Action::Edit(edit),
                                title,
                                s.editor.action == Some(edit),
                            ));
                        }
                    }
                    Some(Action::Back)
                } else if confirming {
                    frame.modal = "order".into();
                    frame.modal_title = tr("Save the new order?").into();
                    for choice in LEAVE_CHOICES {
                        frame.choices.push(control(
                            Action::Order(choice),
                            order_choice_label(choice),
                            s.editor.leave_choice == choice,
                        ));
                    }
                    Some(Action::Back)
                } else {
                    None
                };
                frame.dismiss = dismiss.map_or(0, register);
                Projection {
                    frame,
                    actions,
                    identity: Some(Identity {
                        opening: meta.opening,
                        scope: s.scope.clone(),
                        placement: s.placement.clone(),
                        focus: if s.editor.action.is_some()
                            || s.editor.text.is_some()
                            || s.bulk_visibility.is_some()
                        {
                            s.editor.focus.clone()
                        } else {
                            None
                        },
                        selected: if s.editor.action.is_some() || s.bulk_visibility.is_some() {
                            s.editor.selected.clone()
                        } else {
                            BTreeSet::new()
                        },
                        order: s.editor.order_ids(),
                        dragging: s.dragging,
                        bulk_items: if s.bulk_visibility.is_some() {
                            s.editor
                                .items
                                .iter()
                                .map(|item| (item.id.clone(), item.hidden))
                                .collect()
                        } else {
                            Vec::new()
                        },
                    }),
                }
            })
            .unwrap_or_default()
    }
}
