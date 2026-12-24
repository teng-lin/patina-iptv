//! Custom groups and filtered bulk membership page.
//!
//! Pure view over [`CustomGroupsStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

use std::rc::Rc;

use iptv_presentation::custom_groups::Text;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::LIST_ITEM;
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::kit::ui_kit::entry::{self, KitSheet};
use crate::stores::custom_groups::{
    ControlFact, CustomGroupsStatus, CustomGroupsStore, CustomGroupsSummary, CustomGroupsView,
};

#[cfg(feature = "mixed-screens")]
mod pilot;
#[cfg(feature = "mixed-screens")]
pub(crate) use crate::stores::custom_groups::{OrdinaryAction, OrdinaryControls};
#[cfg(feature = "mixed-screens")]
pub(crate) use pilot::{CustomGroupsFrame, Model};

/// Optional per-window renderer supplied by the desktop/mobile composition root.
#[cfg(feature = "mixed-screens")]
pub(crate) type CustomGroupsRenderer = Prop<Option<Renderer<CustomGroupsFrame>>>;

/// Under the screen's title: what copying and moving do.
const CAPTION: &str = crate::kit::i18n::key(
    "Copy adds membership. Move transfers between custom groups. \
     Channels and provider groups are retained.",
);

fn caption() -> &'static str {
    tr(CAPTION)
}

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

fn entry_sheet(store: CustomGroupsStore, kit: Kit, touch: TouchHook) -> View {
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
    .test_id("custom-groups-editor")
}

/// Row `at` of the page's controls (its actions and the groups).
fn control_row(
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: usize,
) -> impl IntoElement {
    let label = move || store.control_at(at).map(control_label).unwrap_or_default();
    let focused = move || store.focused_control() == Some(at);
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    let native = move || list_rows::name(size, label).text_color(move || mark().text());
    // Group names and search input are arbitrary text. Only send fixed actions.
    let public_action = move || {
        store
            .control_at(at)
            .filter(|fact| !matches!(fact, ControlFact::Group { .. } | ControlFact::Search { .. }))
    };
    list_rows::row(size, ROW, mark)
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(label)
        .on_press(move || {
            touch.notify();
            store.act(at);
        })
        .test_id(&format!("custom-control-{at}"))
        .child(
            when(
                move || public_action().is_some(),
                move || {
                    paint(
                        move || {
                            let action = public_action();
                            DisplayRow {
                                role: "custom-group".into(),
                                destructive: matches!(
                                    action,
                                    Some(
                                        ControlFact::DeleteGroup
                                            | ControlFact::DeleteConfirm
                                            | ControlFact::RemoveSelected
                                    )
                                ),
                                title: action.map(control_label).unwrap_or_default(),
                                focused: mark() == Mark::Focused,
                                font_size: size.text_px(LIST_ITEM).0,
                                ..Default::default()
                            }
                        },
                        native,
                    )
                },
            )
            .otherwise(native),
        )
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
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    list_rows::row(size, ROW, mark)
        .role(AccessibilityRole::Checkbox)
        .accessible(true)
        .label(label)
        .on_press(move || {
            touch.notify();
            toggle();
        })
        .flex_row()
        .items_center()
        .justify_start()
        .child(when(is_selected, move || {
            paint(
                move || DisplayRow {
                    role: "custom-member".into(),
                    title: "✓ ".into(),
                    focused: mark() == Mark::Focused,
                    selected: true,
                    font_size: size.text_px(LIST_ITEM).0,
                    ..Default::default()
                },
                move || list_rows::name(size, "✓ ").text_color(move || mark().text()),
            )
        }))
        .child(
            list_rows::name(size, move || {
                store
                    .member_at(at.index())
                    .map(|row| row.name)
                    .unwrap_or_default()
            })
            .flex_1()
            .text_color(move || mark().text()),
        )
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

fn native_chrome(
    store: CustomGroupsStore,
    facts: Memo<Option<CustomGroupsView>>,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> View {
    view()
        .gap(move || size.px(12.0))
        .child(ui_kit::header_kit(
            kit,
            touch,
            size,
            tr("Custom groups"),
            move || store.close(),
        ))
        .child(ui_kit::caption(size, caption()))
        .child(ui_kit::body(size, move || {
            facts
                .get()
                .map(|v| status_text(v.status))
                .unwrap_or_default()
        }))
        .child(ui_kit::heading(size, move || {
            facts
                .get()
                .map(|v| summary_text(v.summary))
                .unwrap_or_default()
        }))
}

pub(crate) fn layer(
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            let facts = computed(move || store.view());
            let contents_hidden =
                move || facts.with(|v| v.as_ref().is_some_and(|v| v.editing.is_some()));
            let controls = element_ref();
            let members = element_ref();
            effect(move || {
                if let Some(v) = facts.get() {
                    if let Some(at) = v.focused_control {
                        controls.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                    } else if let Some(at) = v.focused_member_index {
                        members.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                    }
                }
            });
            let rows = move || facts.with(|v| v.as_ref().map_or(0, |v| v.controls_len));
            let pitch = crate::kit::list_rows::pitch(size, crate::kit::list_rows::ROW);
            ui_kit::screen_kit(kit, size)
                .test_id("custom-groups-screen")
                .accessibility_elements_hidden(covered)
                .child(
                    view()
                        .accessibility_elements_hidden(contents_hidden)
                        .child(native_chrome(store, facts, kit, touch, size)),
                )
                .child(
                    list(rows, move |at| {
                        control_row(store, kit, touch, size, at.index())
                    })
                    .test_id("custom-groups-list")
                    .element_ref(&controls)
                    .accessibility_elements_hidden(contents_hidden)
                    .estimated_item_size(pitch)
                    .h(move || {
                        let on_members =
                            facts.with(|v| v.as_ref().is_some_and(|v| v.on_members_page));
                        px(size.of(if on_members { 260.0 } else { 480.0 }))
                    }),
                )
                .child(when(
                    move || facts.with(|v| v.as_ref().is_some_and(|v| v.on_members_page)),
                    move || {
                        list(
                            move || facts.with(|v| v.as_ref().map_or(0, |v| v.members_len)),
                            move |at| member_row(store, kit, touch, size, at),
                        )
                        .test_id("custom-members-list")
                        .element_ref(&members)
                        .accessibility_elements_hidden(contents_hidden)
                        .estimated_item_size(pitch)
                        .flex_1()
                    },
                ))
                .child(when(contents_hidden, move || {
                    entry_sheet(store, kit, touch)
                }))
        },
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<CustomGroupsRenderer>,
    bind: impl Fn(Model) -> Memo<(u32, CustomGroupsFrame)> + Copy + 'static,
    store: CustomGroupsStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    let Some(render) = render else {
        return layer(store, kit, touch, covered).into_element();
    };
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            let facts = computed(move || store.view());
            let contents_hidden =
                move || facts.with(|v| v.as_ref().is_some_and(|v| v.editing.is_some()));
            let projected = computed(move || render.get().is_some());
            let split_at = move || {
                if projected.get() {
                    facts.with(|v| v.as_ref().map_or(0, |v| v.ordinary_len))
                } else {
                    0
                }
            };
            let controls = element_ref();
            let members = element_ref();
            effect(move || {
                if let Some(v) = facts.get() {
                    if let Some(at) = v.focused_control {
                        if let Some(at) = at.checked_sub(split_at()) {
                            controls.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                        }
                    } else if let Some(at) = v.focused_member_index {
                        members.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
                    }
                }
            });
            let chrome = when(projected, move || {
                let frame = bind(Model::new(store, facts, kit, size, covered));
                dynamic(move || {
                    let render = render.get()?;
                    let (visual_mount, frame) = frame.get();
                    (!frame.title.is_empty()).then(|| {
                        let key = format!("{}:{}", frame.surface, visual_mount);
                        render.render(key, frame)
                    })
                })
            })
            .otherwise(move || native_chrome(store, facts, kit, touch, size));
            let rows = move || {
                let offset = split_at();
                facts.with(|v| {
                    v.as_ref()
                        .map_or(0, |v| v.controls_len.saturating_sub(offset))
                })
            };
            let pitch = crate::kit::list_rows::pitch(size, crate::kit::list_rows::ROW);
            ui_kit::screen_kit(kit, size)
                .test_id("custom-groups-screen")
                .accessibility_elements_hidden(covered)
                .child(
                    view()
                        .accessibility_elements_hidden(contents_hidden)
                        .child(chrome),
                )
                .child(when(
                    move || !projected.get() || rows() > 0,
                    move || {
                        let is_projected = projected.get_untracked();
                        let initial_offset = untracked(split_at);
                        let groups = list(rows, move |at| {
                            control_row(store, kit, touch, size, split_at() + at.index())
                        })
                        .test_id("custom-groups-list")
                        .element_ref(&controls)
                        .accessibility_elements_hidden(contents_hidden)
                        .estimated_item_size(pitch)
                        .h(move || {
                            let on_members =
                                facts.with(|v| v.as_ref().is_some_and(|v| v.on_members_page));
                            let height = size.of(if on_members { 260.0 } else { 480.0 });
                            if projected.get() {
                                px((height - pitch().0 * split_at() as f32 - size.of(12.0))
                                    .max(0.0))
                            } else {
                                px(height)
                            }
                        });
                        if is_projected
                            && let Some(index) = facts.with_untracked(|v| {
                                v.as_ref()?.focused_control?.checked_sub(initial_offset)
                            })
                        {
                            groups.initial_scroll_index(index)
                        } else {
                            groups
                        }
                    },
                ))
                .child(when(
                    move || facts.with(|v| v.as_ref().is_some_and(|v| v.on_members_page)),
                    move || {
                        list(
                            move || facts.with(|v| v.as_ref().map_or(0, |v| v.members_len)),
                            move |at| member_row(store, kit, touch, size, at),
                        )
                        .test_id("custom-members-list")
                        .element_ref(&members)
                        .accessibility_elements_hidden(contents_hidden)
                        .estimated_item_size(pitch)
                        .flex_1()
                    },
                ))
                .child(when(contents_hidden, move || {
                    entry_sheet(store, kit, touch)
                }))
        },
    )
    .into_element()
}
