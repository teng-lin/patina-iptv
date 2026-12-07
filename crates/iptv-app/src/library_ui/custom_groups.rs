//! Custom groups and filtered bulk membership page.
//!
//! Pure view over [`CustomGroupsStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

use std::rc::Rc;

use iptv_presentation::custom_groups::Text;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::kit::ui_kit::entry::{self, KitSheet};
use crate::stores::custom_groups::{
    ControlFact, CustomGroupsStatus, CustomGroupsStore, CustomGroupsSummary,
};

/// Under the screen's title: what copying and moving do.
const CAPTION: &str = crate::kit::i18n::key(
    "Copy adds membership. Move transfers between custom groups. \
     Channels and provider groups are retained.",
);

/// A group's row: its name and how many channels it has.
fn group_label(name: &str, channels: u32) -> String {
    trf(
        "{name} · {count, plural, one {# channel} other {# channels}}",
        &[("name", name.into()), ("count", channels.into())],
    )
}

fn status_text(status: CustomGroupsStatus) -> String {
    match status {
        CustomGroupsStatus::None => String::new(),
        CustomGroupsStatus::ReloadFailed => {
            tr("The list could not be reloaded. Reopen it and try again.").into()
        }
        CustomGroupsStatus::SaveFailed => {
            tr("The change could not be saved. Reopen the list and try again.").into()
        }
        CustomGroupsStatus::EnterGroupName => tr("Enter a group name.").into(),
        CustomGroupsStatus::GroupSaved => tr("Group saved.").into(),
        CustomGroupsStatus::Moved(count) => trf(
            "{count, plural, one {# channel moved.} other {# channels moved.}}",
            &[("count", count.into())],
        ),
        CustomGroupsStatus::Copied(count) => trf(
            "{count, plural, one {# channel copied.} other {# channels copied.}}",
            &[("count", count.into())],
        ),
    }
}

fn summary_text(summary: CustomGroupsSummary) -> String {
    match summary {
        CustomGroupsSummary::Members {
            selected,
            matching,
            total,
        } => trf(
            "{selected} selected · {matching} matching · {total} total",
            &[
                ("selected", selected.into()),
                ("matching", matching.into()),
                ("total", total.into()),
            ],
        ),
        CustomGroupsSummary::DeleteConfirm => tr("Delete this group? Channels are kept.").into(),
        CustomGroupsSummary::Groups { count } => trf(
            "{count, plural, one {# custom group} other {# custom groups}}",
            &[("count", count.into())],
        ),
    }
}

fn control_label(fact: ControlFact) -> String {
    match fact {
        ControlFact::NewGroup => tr("New group").into(),
        ControlFact::BrowseAllChannels => tr("Browse all channels").into(),
        ControlFact::Group { name, channels } => group_label(&name, channels),
        ControlFact::EditMembers => tr("Edit members").into(),
        ControlFact::RenameGroup => tr("Rename group").into(),
        ControlFact::ReorderMembers => tr("Reorder members").into(),
        ControlFact::DeleteGroup => tr("Delete group").into(),
        ControlFact::Back => tr("Back").into(),
        ControlFact::Search { query } => trf(
            "Search · {query}",
            &[(
                "query",
                if query.is_empty() {
                    tr("all channels")
                } else {
                    query.as_str()
                }
                .into(),
            )],
        ),
        ControlFact::SelectFiltered => tr("Select filtered").into(),
        ControlFact::ClearSelection => tr("Clear selection").into(),
        ControlFact::CopySelected => tr("Copy selected").into(),
        ControlFact::MoveSelected => tr("Move selected").into(),
        ControlFact::RemoveSelected => tr("Remove selected").into(),
        ControlFact::Cancel => tr("Cancel").into(),
        ControlFact::DeleteConfirm => tr("Delete group and memberships").into(),
    }
}

fn entry_sheet(store: CustomGroupsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let filter = store
        .view()
        .is_some_and(|v| v.editing == Some(Text::Filter));
    entry::panel_kit(
        kit,
        touch,
        KitSheet {
            label: if filter {
                tr("Find channels")
            } else {
                tr("Group name")
            }
            .into(),
            placeholder: tr("Enter text"),
            keyboard: KeyboardType::Default,
            masked: false,
            current: Rc::new(move || store.view().map(|v| v.editing_text).unwrap_or_default()),
            note: Rc::new(move || {
                store
                    .view()
                    .map(|v| status_text(v.status))
                    .unwrap_or_default()
            }),
            set: Rc::new(move |value| store.set_text(value)),
            done: Rc::new(move || store.commit_text()),
            cancel: Rc::new(move || store.cancel_text()),
        },
    )
}

/// Row `at` of the page's controls (its actions and the groups).
fn control_row(
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    let label = move || {
        store
            .control_at(at.index())
            .map(control_label)
            .unwrap_or_default()
    };
    let focused = move || store.focused_control() == Some(at.index());
    ui_kit::action_kit(kit, touch, size, label, focused, 0xFFFFFF, move || {
        store.act(at.index())
    })
    .role(AccessibilityRole::Button)
    .test_id(&format!("custom-control-{}", at.index()))
}

/// Row `at` of the members shown: its name, checked while selected. A
/// press focuses the member and toggles its selection.
fn member_row(
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    let label = move || {
        store
            .member_at(at.index())
            .map(|row| format!("{}{}", if row.selected { "✓ " } else { "" }, row.name))
            .unwrap_or_default()
    };
    let focused = move || store.member_at(at.index()).is_some_and(|row| row.focused);
    let is_selected = move || store.member_at(at.index()).is_some_and(|row| row.selected);
    let toggle = move || {
        if let Some(row) = store.member_at(at.index()) {
            store.toggle_member(&row.id);
        }
    };
    ui_kit::action_kit(kit, touch, size, label, focused, 0xFFFFFF, toggle)
        .role(AccessibilityRole::Checkbox)
        .accessibility_state(move || AccessibilityState {
            checked: Some(if is_selected() {
                Checked::True
            } else {
                Checked::False
            }),
            ..Default::default()
        })
        .test_id(&format!("custom-member-{}", at.index()))
}

pub(crate) fn layer(
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    let contents_hidden = move || store.view().is_some_and(|v| v.editing.is_some());
    when(
        move || store.is_open(),
        move || {
            let controls = element_ref();
            let members = element_ref();
            effect(move || {
                if let Some(v) = store.view() {
                    if let Some(at) = v.focused_control {
                        controls.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                    } else if let Some(at) = v.focused_member_index {
                        members.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                    }
                }
            });
            ui_kit::screen_kit(kit, size)
                .test_id("custom-groups-screen")
                .accessibility_elements_hidden(covered)
                .child(
                    ui_kit::header_kit(kit, touch, size, tr("Custom groups"), move || {
                        store.close()
                    })
                    .accessibility_elements_hidden(contents_hidden),
                )
                .child(
                    ui_kit::caption(size, tr(CAPTION))
                        .accessibility_elements_hidden(contents_hidden),
                )
                .child(
                    ui_kit::body(size, move || {
                        store
                            .view()
                            .map(|v| status_text(v.status))
                            .unwrap_or_default()
                    })
                    .accessibility_elements_hidden(contents_hidden),
                )
                .child(
                    ui_kit::heading(size, move || {
                        store
                            .view()
                            .map(|v| summary_text(v.summary))
                            .unwrap_or_default()
                    })
                    .accessibility_elements_hidden(contents_hidden),
                )
                .child(
                    list(
                        move || store.view().map(|v| v.controls_len).unwrap_or(0),
                        move |at| control_row(store, kit, touch, size, at),
                    )
                    .element_ref(&controls)
                    .accessibility_elements_hidden(contents_hidden)
                    .estimated_item_size(crate::kit::list_rows::pitch(
                        size,
                        crate::kit::list_rows::ROW,
                    ))
                    .h(move || {
                        let on_members = store.view().is_some_and(|v| v.on_members_page);
                        size.px(if on_members { 260.0 } else { 480.0 })
                    }),
                )
                .child(when(
                    move || store.view().is_some_and(|v| v.on_members_page),
                    move || {
                        list(
                            move || store.view().map(|v| v.members_len).unwrap_or(0),
                            move |at| member_row(store, kit, touch, size, at),
                        )
                        .element_ref(&members)
                        .accessibility_elements_hidden(contents_hidden)
                        .estimated_item_size(crate::kit::list_rows::pitch(
                            size,
                            crate::kit::list_rows::ROW,
                        ))
                        .flex_1()
                    },
                ))
                .child(when(contents_hidden, move || {
                    entry_sheet(store, kit, touch)
                }))
        },
    )
}
