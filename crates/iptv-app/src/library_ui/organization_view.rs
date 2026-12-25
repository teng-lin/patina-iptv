//! Channel and provider-group organization, including hidden-item recovery.
//!
//! Pure view over [`OrganizationStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

use std::rc::Rc;

#[cfg(feature = "mixed-screens")]
pub(crate) mod mixed;

use iptv_core::organization::BlockReading;
use iptv_library::OrganizationScope as Kind;
use iptv_presentation::organization::{Action as Edit, LEAVE_CHOICES, Mode, Open, Placement};
use iptv_presentation::reorder::LeaveChoice;
use nsh_core::{Checked, prelude::*};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY};
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::organization_words::sort_label;
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::reorder_drag::{self, DragCallbacks, DragList, order_outline_kit};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::kit::ui_kit::entry::{KitSheet, panel_kit};
use crate::stores::organization::{OrganizationStore, block_reading, is_contents_hidden};

#[derive(Clone, Copy)]
pub(crate) struct OrganizationSlots {
    pub(crate) header: Prop<Option<Slot>>,
    pub(crate) controls: Prop<Option<Slot>>,
    pub(crate) modal: Prop<Option<Slot>>,
}

fn slot_or(slot: Option<Prop<Option<Slot>>>, fallback: impl FnOnce() -> AnyElement) -> AnyElement {
    slot.map_or_else(fallback, |slot| slot.place(|s| s))
}

fn mixed_modal(slots: OrganizationSlots) -> AnyElement {
    slots.modal.place(|s| {
        s.absolute()
            .inset_0()
            .pointer_events(PointerEvents::BoxNone)
    })
}

fn label(edit: Edit, hidden: bool, blocked: bool, groups: bool) -> &'static str {
    match edit {
        Edit::Visibility => match (hidden, groups) {
            (true, true) => tr("Show group"),
            (false, true) => tr("Hide group"),
            (true, false) => tr("Show channel"),
            (false, false) => tr("Hide channel"),
        },
        Edit::Rename => tr("Rename"),
        Edit::ResetName => tr("Use provider name"),
        Edit::Earlier => tr("Move earlier"),
        Edit::Later => tr("Move later"),
        Edit::First => tr("Move to first"),
        Edit::Last => tr("Move to last"),
        Edit::ResetOrder => tr("Restore provider order"),
        Edit::Select => tr("Select / deselect for bulk visibility"),
        Edit::HideSelected => tr("Hide selected"),
        Edit::ShowSelected => tr("Show selected"),
        Edit::HideAll => tr("Hide all"),
        Edit::ShowAll => tr("Show all"),
        Edit::Blocking => match (blocked, groups) {
            (true, true) => tr("Unblock group"),
            (false, true) => tr("Block group"),
            (true, false) => tr("Unblock channel"),
            (false, false) => tr("Block channel"),
        },
        Edit::Channels => tr("Manage channels in this group"),
        Edit::Reorder => tr("Reorder groups"),
        Edit::SortOptions if groups => tr("Group order"),
        Edit::SortOptions | Edit::SortChannels => tr("Channel order"),
        Edit::Sort(sort) => sort_label(sort),
    }
}

fn screen_title(s: &Open) -> &'static str {
    match s.editor.mode {
        Mode::Visibility => return tr("Manage hidden channels…"),
        Mode::Blocking => return tr("Manage blocked channels…"),
        Mode::Reorder if s.scope.is_none() => return tr("Reorder playlists"),
        Mode::Reorder if s.kind() == Some(&Kind::Groups) => return tr("Reorder groups"),
        Mode::Reorder => return tr("Reorder channels"),
        _ => {}
    }
    match s.kind() {
        Some(Kind::Groups) => tr("Organize groups"),
        Some(Kind::Favorites) => tr("Order favorites"),
        Some(Kind::GroupChannels(_)) => tr("Organize group channels"),
        Some(Kind::CustomChannels(_)) => tr("Order custom-group members"),
        Some(Kind::Channels) => tr("Organize channels"),
        None => tr("Reorder playlists"),
    }
}

fn screen_caption(s: &Open) -> &'static str {
    match s.editor.mode {
        Mode::Visibility => return tr("OK changes visibility."),
        Mode::Blocking => return tr("OK blocks or unblocks the focused channel."),
        _ => {}
    }
    match s.kind() {
        Some(Kind::Favorites) => {
            tr("Order applies to favorites. Names and visibility apply across this playlist.")
        }
        Some(Kind::GroupChannels(_)) => tr("Order applies only to this group. \
                Names and visibility apply across this playlist."),
        Some(Kind::CustomChannels(_)) => {
            tr("Order applies only to these members. Edit membership in Custom groups.")
        }
        _ => tr("Includes hidden items. OK opens actions; \
                select items for bulk hide/show. Back returns."),
    }
}

fn reordering(store: OrganizationStore) -> bool {
    store
        .read_screen(|s| s.editor.reorder.is_some())
        .unwrap_or(false)
}

fn confirming_order(store: OrganizationStore) -> bool {
    store
        .read_screen(|s| {
            s.editor
                .reorder
                .as_ref()
                .is_some_and(|order| order.is_confirming())
        })
        .unwrap_or(false)
}

fn contents_hidden(store: OrganizationStore) -> bool {
    store.read_screen(is_contents_hidden).unwrap_or(false)
}

fn placement(store: OrganizationStore) -> Placement {
    store
        .read_screen(|s| s.placement.clone())
        .unwrap_or_default()
}

fn order_selection(store: OrganizationStore) -> Option<usize> {
    store
        .read_screen(|s| {
            let order = s.editor.reorder.as_ref()?;
            order.selected()?;
            order.focus_index()
        })
        .flatten()
}

fn reorder_hint(store: OrganizationStore, kit: Kit) -> &'static str {
    reorder_hint_for(store, kit.keys_shown())
}

fn reorder_hint_for(store: OrganizationStore, keys_shown: bool) -> &'static str {
    let meta = store.view_meta();
    if !reordering(store) {
        ""
    } else if matches!(placement(store), Placement::Guide { .. }) {
        if meta.drag_editing && !keys_shown {
            tr("Drag a handle to move a channel.")
        } else if meta.is_desktop {
            tr("Enter picks up or places · ↑/↓ move · ←/→ jump to either end")
        } else {
            tr("OK picks up or places · ↑/↓ move · ←/→ jump to either end")
        }
    } else if meta.drag_editing && !keys_shown {
        tr("Drag the handles to reorder.")
    } else {
        let selected = order_selection(store).is_some();
        match (meta.is_desktop, selected) {
            (true, true) => tr("Use the arrows to move. Press Enter to place."),
            (true, false) => tr("Press Enter to select a row."),
            (false, true) => tr("Use the arrows to move. Press OK to place."),
            (false, false) => tr("Press OK to select a row."),
        }
    }
}

fn item_row(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
    focus: Memo<Option<usize>>,
) -> impl IntoElement {
    let item = move || {
        store
            .read_screen(|s| s.editor.rows().get(at.index()).cloned())
            .flatten()
    };
    let focused = move || focus.get() == Some(at.index());
    let grabbed = move || {
        store
            .read_screen(|s| {
                let row = s.editor.rows().get(at.index())?;
                let selected = s.editor.reorder.as_ref()?.selected()?;
                Some(selected.id == row.id)
            })
            .flatten()
            .unwrap_or(false)
    };
    let mark = move || Mark::of(kit.keys_shown() && focused() && !grabbed(), false);
    let visibility = move || {
        store
            .read_screen(|s| s.editor.mode == Mode::Visibility)
            .unwrap_or(false)
    };
    let shown = move || {
        store
            .read_screen(|s| s.editor.rows().get(at.index()).is_some_and(|i| !i.hidden))
            .unwrap_or(false)
    };
    let status = move || {
        store
            .read_screen(|s| {
                let i = s.editor.rows().get(at.index())?;
                if i.hidden && s.scope.is_none() {
                    return Some(tr("Hidden").to_owned());
                }
                if s.editor.reorder.is_some() || s.editor.mode == Mode::Visibility {
                    return Some(String::new());
                }
                let reading = block_reading(s, &i.id);
                if s.editor.mode == Mode::Blocking {
                    let status = match reading {
                        BlockReading::Unblocked => tr("Unblocked"),
                        BlockReading::Blocked => tr("Blocked"),
                        BlockReading::ByGroup => tr("Blocked by group"),
                    };
                    return Some(status.to_owned());
                }
                let selected = s.editor.selected.contains(&i.id);
                let shown = if i.hidden {
                    tr("Hidden")
                } else {
                    tr("Visible")
                };
                let shown = if reading != BlockReading::Unblocked {
                    trf("{state} · Blocked", &[("state", shown.into())])
                } else {
                    shown.to_owned()
                };
                Some(if selected {
                    trf("Selected · {state}", &[("state", shown.as_str().into())])
                } else {
                    shown
                })
            })
            .flatten()
    };
    let is_selected = move || {
        store
            .read_screen(|s| {
                s.editor
                    .rows()
                    .get(at.index())
                    .is_some_and(|i| s.editor.selected.contains(&i.id))
            })
            .unwrap_or(false)
    };
    let name = move || item().map(|i| i.name).unwrap_or_default();
    list_rows::row(size, ROW, mark)
        .label(move || match status().filter(|s| !s.is_empty()) {
            Some(state) => format!("{} · {state}", name()),
            None => name(),
        })
        .test_id(&format!("organization-row-{}", at.index()))
        .role(move || {
            if visibility() {
                AccessibilityRole::Switch
            } else {
                AccessibilityRole::Row
            }
        })
        .accessibility_state(move || AccessibilityState {
            selected: is_selected() || grabbed(),
            checked: visibility().then(|| {
                if shown() {
                    Checked::True
                } else {
                    Checked::False
                }
            }),
            ..Default::default()
        })
        .flex_row()
        .items_center()
        .on_press(move || {
            if !contents_hidden(store)
                && let Some(i) = item()
            {
                touch.notify();
                store.activate_row(i.id);
            }
        })
        .child(
            ui_kit::label(size, name)
                .flex_1()
                .text_color(move || mark().text()),
        )
        .child(when(visibility, move || {
            visibility_switch(kit, size, shown)
        }))
        // Channel/group names and the drag target never leave the native row.
        .child(paint(
            move || DisplayRow {
                role: "organization".into(),
                title: status().unwrap_or_default(),
                focused: mark() == Mark::Focused,
                selected: is_selected() || grabbed(),
                font_size: size.text_px(LIST_SECONDARY).0,
                ..Default::default()
            },
            move || {
                ui_kit::detail(size, move || status().unwrap_or_default())
                    .text_color(move || mark().secondary())
            },
        ))
        .child(when(
            move || {
                reordering(store)
                    && (store.view_meta().drag_editing
                        || store.read_screen(|s| s.scope.is_none()).unwrap_or(false))
            },
            move || {
                // Only the inline guide group column shares the guide grip.
                // The viewport responder still owns every drag and cancellation.
                when(
                    move || placement(store) == Placement::Groups,
                    move || {
                        view()
                            .test_id(&format!("reorder-handle-{}", at.index()))
                            .cursor(Cursor::Grab)
                            .accessibility_elements_hidden(true)
                            .w(move || size.px(reorder_drag::GRIP_COLUMN - 2.0 * list_rows::INSET))
                            .items_center()
                            .justify_center()
                            .child(paint(
                                move || DisplayRow {
                                    role: "guide-reorder-grip".into(),
                                    title: "≡".into(),
                                    focused: mark() == Mark::Focused,
                                    selected: grabbed(),
                                    font_size: size.of(24.0),
                                    ..Default::default()
                                },
                                move || reorder_drag::grip(size),
                            ))
                    },
                )
                .otherwise(move || reorder_drag::handle(size, at.index()))
            },
        ))
        .child(order_outline_kit(kit, grabbed))
}

fn visibility_switch(kit: Kit, size: Scale, shown: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .relative()
        .w(move || size.px(40.0))
        .h(move || size.px(22.0))
        .rounded(px(20.0))
        .accessibility_elements_hidden(true)
        .bg(move || {
            if shown() {
                rgb(kit.with_theme(|theme| theme.accent.light))
            } else {
                crate::tint(0xFFFFFF, 0x40)
            }
        })
        .child(
            view()
                .absolute()
                .top(move || size.px(3.0))
                .left(move || size.px(if shown() { 21.0 } else { 3.0 }))
                .size(move || size.px(16.0))
                .rounded(px(12.0))
                .bg(rgb(0xFFFFFF)),
        )
}

fn actions_sheet(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let name = move || {
        store
            .read_screen(|s| s.editor.focused().map(|i| i.name.clone()))
            .flatten()
            .unwrap_or_default()
    };
    view()
        .accessibility_elements_hidden(move || {
            store
                .read_screen(|screen| {
                    screen.editor.text.is_some()
                        || screen.editor.sort_focus.is_some()
                        || screen.bulk_visibility.is_some()
                })
                .unwrap_or(false)
        })
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(crate::tint(0, 160))
                .on_press(move || {
                    store.back();
                }),
        )
        .child(
            ui_kit::card_kit(kit, size, 620.0)
                .child(ui_kit::title(size, name))
                .child(actions_list(store, kit, touch, size)),
        )
}

fn actions_list(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let rows = element_ref();
    effect(move || {
        if let Some(at) = store
            .read_screen(|s| {
                s.editor
                    .action
                    .and_then(|edit| s.editor.actions().iter().position(|action| *action == edit))
            })
            .flatten()
        {
            rows.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
        }
    });
    list(
        move || store.read_screen(|s| s.editor.actions().len()).unwrap_or(0),
        move |at| action_row(store, kit, touch, size, at),
    )
    .element_ref(&rows)
    .estimated_item_size(list_rows::pitch(size, ROW))
    .h(move || size.px(420.0))
}

fn action_row(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    let edit = move || {
        store
            .read_screen(|s| s.editor.actions().get(at.index()).copied())
            .flatten()
    };
    let title = move || {
        store
            .read_screen(|s| {
                let current_edit = s.editor.actions().get(at.index()).copied()?;
                let item = s.editor.focused()?;
                s.kind()?;
                let reading = block_reading(s, &item.id);
                if reading == BlockReading::ByGroup && current_edit == Edit::Blocking {
                    return Some(tr("Blocked by group"));
                }
                let blocked = reading != BlockReading::Unblocked;
                Some(label(
                    current_edit,
                    item.hidden,
                    blocked,
                    s.kind() == Some(&Kind::Groups),
                ))
            })
            .flatten()
            .unwrap_or("")
    };
    let focused = move || {
        store
            .read_screen(|s| {
                s.editor.action.is_some()
                    && s.editor.action == s.editor.actions().get(at.index()).copied()
            })
            .unwrap_or(false)
    };
    let mark = move || Mark::of(focused() && kit.keys_shown(), false);
    list_rows::row(size, ROW, mark)
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(title)
        .on_press(move || {
            touch.notify();
            if let Some(edit) = edit() {
                store.perform(edit);
            }
        })
        .child(paint(
            move || DisplayRow {
                role: "organization-action".into(),
                title: title().to_owned(),
                focused: mark() == Mark::Focused,
                font_size: size.text_px(LIST_ITEM).0,
                ..Default::default()
            },
            move || list_rows::name(size, title).text_color(move || mark().text()),
        ))
}

fn modal(
    store: OrganizationStore,
    kit: Kit,
    size: Scale,
    title: &'static str,
    contents: impl IntoElement,
) -> impl IntoElement {
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(crate::tint(0, 160))
                .on_press(move || {
                    store.back();
                }),
        )
        .child(
            ui_kit::card_kit(kit, size, 620.0)
                .child(ui_kit::title(size, title))
                .child(contents),
        )
}

fn sort_sheet_title(s: &Open) -> &'static str {
    match (
        matches!(s.placement, Placement::Sort(_)),
        s.kind() == Some(&Kind::Groups),
    ) {
        (true, true) => tr("Group order"),
        (true, false) => tr("Channel order"),
        _ => tr("Sort order"),
    }
}

fn order_choice_label(choice: LeaveChoice) -> &'static str {
    match choice {
        LeaveChoice::Save => tr("Save order"),
        LeaveChoice::Discard => tr("Discard changes"),
        LeaveChoice::Stay => tr("Keep editing"),
    }
}

fn name_placeholder(placement: &Placement) -> &'static str {
    if matches!(
        placement,
        Placement::RenameGroup {
            restore_name: false
        }
    ) {
        tr("Enter text")
    } else {
        tr("Empty restores the provider name")
    }
}

fn sort_sheet(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let title = store
        .read_screen(sort_sheet_title)
        .unwrap_or(tr("Sort order"));
    let scroll = ui_kit::FocusScroll::new();
    let sorts = store.read_screen(|s| s.editor.sorts()).unwrap_or_default();
    modal(
        store,
        kit,
        size,
        title,
        scroll
            .view()
            .max_h(move || px(crate::kit::viewport::size().height.0 * 0.67))
            .children(sorts.iter().copied().map(|sort| {
                let focused = move || {
                    store
                        .read_screen(|s| s.editor.sort_focus == Some(sort))
                        .unwrap_or(false)
                };
                scroll.control(
                    ui_kit::action_kit(
                        kit,
                        touch,
                        size,
                        move || {
                            if store
                                .read_screen(|s| s.editor.sort == sort)
                                .unwrap_or(false)
                            {
                                format!("✓ {}", sort_label(sort))
                            } else {
                                sort_label(sort).to_owned()
                            }
                        },
                        focused,
                        0xFFFFFF,
                        move || store.perform(Edit::Sort(sort)),
                    ),
                    focused,
                )
            })),
    )
}

fn bulk_visibility_sheet(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let title = if store
        .read_screen(|s| s.bulk_visibility.map(|(edit, _)| edit))
        .flatten()
        == Some(Edit::HideAll)
    {
        tr("Hide all")
    } else {
        tr("Show all")
    };
    modal(
        store,
        kit,
        size,
        title,
        view().children([false, true].map(|confirm| {
            ui_kit::action_kit(
                kit,
                touch,
                size,
                if confirm { tr("Confirm") } else { tr("Cancel") },
                move || {
                    store
                        .read_screen(|s| {
                            s.bulk_visibility.is_some_and(|(_, focus)| focus == confirm)
                        })
                        .unwrap_or(false)
                },
                0xFFFFFF,
                move || store.resolve_bulk_visibility(confirm),
            )
        })),
    )
}

fn confirm_order_sheet(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    modal(
        store,
        kit,
        size,
        tr("Save the new order?"),
        view().children(LEAVE_CHOICES.map(|choice| {
            ui_kit::action_kit(
                kit,
                touch,
                size,
                order_choice_label(choice),
                move || {
                    store
                        .read_screen(|s| s.editor.leave_choice == choice)
                        .unwrap_or(false)
                },
                0xFFFFFF,
                move || store.resolve_order(choice),
            )
        })),
    )
}

fn reorder_panel(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    slots: Option<OrganizationSlots>,
) -> impl IntoElement {
    let title = move || store.read_screen(screen_title).unwrap_or("");
    let saves = move || reordering(store) && !contents_hidden(store);
    let scope = move || store.view_meta().panel_scope_name;
    view()
        .test_id("organization-screen")
        .absolute()
        .inset_0()
        .accessibility_elements_hidden(covered)
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(crate::tint(0, 128))
                .on_press(move || {
                    store.back();
                }),
        )
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .right(px(0.0))
                .w_full()
                .max_w(move || size.px(560.0))
                .pt_safe_area()
                .px(move || size.px(16.0))
                .py(move || size.px(14.0))
                .gap(move || size.px(8.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .child(slot_or(slots.map(|s| s.header), || {
                    view()
                        .accessibility_elements_hidden(move || contents_hidden(store))
                        .gap(px(4.0))
                        .child(ui_kit::title(size, title))
                        .child(when(
                            move || !scope().is_empty(),
                            move || ui_kit::label(size, scope),
                        ))
                        .child(ui_kit::caption(size, move || reorder_hint(store, kit)))
                        .into_element()
                }))
                .child(editor_rows(store, kit, touch, size))
                .child(slot_or(slots.map(|s| s.controls), || {
                    when(
                        move || saves() && store.view_meta().drag_editing,
                        move || {
                            view()
                                .flex_row()
                                .justify_between()
                                .child(ui_kit::action_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Close"),
                                    || false,
                                    0xFFFFFF,
                                    move || {
                                        store.back();
                                    },
                                ))
                                .child(ui_kit::action_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Done"),
                                    || false,
                                    0xFFFFFF,
                                    move || store.save_order(),
                                ))
                        },
                    )
                    .into_element()
                })),
        )
        .child(when(
            move || slots.is_none() && confirming_order(store),
            move || confirm_order_sheet(store, kit, touch, size),
        ))
        .children(slots.map(mixed_modal))
}

fn inline_order(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    inline_layout: impl Fn() -> (f32, f32, f32) + Copy + 'static,
    slots: Option<OrganizationSlots>,
) -> impl IntoElement {
    let groups = move || placement(store) == Placement::Groups;
    view()
        .test_id("organization-screen")
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .accessibility_elements_hidden(covered)
        .child(
            view()
                .absolute()
                .right(move || size.px(20.0))
                .bottom(move || {
                    px(crate::kit::viewport::size().height.0
                        - safe_area().top.0
                        - inline_layout().0
                        + size.of(12.0))
                })
                .rounded(px(crate::theme::RADIUS))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .p(size.px(12.0))
                .accessibility_elements_hidden(move || contents_hidden(store))
                .child(slot_or(slots.map(|s| s.header), || {
                    ui_kit::label(size, move || store.read_screen(screen_title).unwrap_or(""))
                        .into_element()
                }))
                .max_w(move || px((crate::kit::viewport::size().width.0 - size.of(40.0)).max(0.0)))
                .child(when(
                    move || slots.is_none(),
                    move || ui_kit::caption(size, move || reorder_hint(store, kit)),
                ))
                .child(slot_or(slots.map(|s| s.controls), || {
                    when(
                        move || {
                            let meta = store.view_meta();
                            meta.is_top_overlay
                                && meta.drag_editing
                                && reordering(store)
                                && !contents_hidden(store)
                                && store
                                    .read_screen(|s| !s.dragging && !s.saving)
                                    .unwrap_or(false)
                        },
                        move || {
                            view()
                                .flex_row()
                                .justify_end()
                                .gap(move || size.px(10.0))
                                .child(ui_kit::action_kit(
                                    kit,
                                    touch,
                                    size,
                                    move || {
                                        if store
                                            .read_screen(|s| s.saved_playlist_positions.is_some())
                                            .unwrap_or(false)
                                        {
                                            tr("Close")
                                        } else {
                                            tr("Cancel")
                                        }
                                    },
                                    || false,
                                    0xFFFFFF,
                                    move || {
                                        store.back();
                                    },
                                ))
                                .child(ui_kit::action_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Save"),
                                    || false,
                                    0xFFFFFF,
                                    move || store.save_order(),
                                ))
                        },
                    )
                    .into_element()
                })),
        )
        .child(when(groups, move || {
            view()
                .absolute()
                .top(move || px(safe_area().top.0 + inline_layout().0))
                .bottom(px(0.0))
                .left(move || px(inline_layout().1))
                .w(move || px(inline_layout().2))
                .px(px(8.0))
                .py(px(6.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                .child(editor_rows(store, kit, touch, size))
        }))
        .child(when(
            move || slots.is_none() && confirming_order(store),
            move || confirm_order_sheet(store, kit, touch, size),
        ))
        .children(slots.map(mixed_modal))
}

fn editor_rows(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let rows = element_ref();
    let drag = DragList::new(
        kit,
        touch,
        size,
        rows,
        DragCallbacks {
            can_grab: Rc::new(move || {
                store.view_meta().drag_editing
                    && store.view_meta().is_top_overlay
                    && reordering(store)
                    && !contents_hidden(store)
            }),
            guide_closed: Rc::new(move || !store.view_meta().is_top_overlay),
            contents_hidden: Rc::new(move || contents_hidden(store)),
            rows_len: Rc::new(move || store.read_screen(|s| s.editor.rows().len()).unwrap_or(0)),
            start: Rc::new(move |from| store.drag_start(from)),
            move_to: Rc::new(move |id, to| store.drag_move(id, to)),
            finish: Rc::new(move |id, from, canceled| store.drag_finish(id, from, canceled)),
        },
    );
    let focus = computed(move || store.read_screen(|s| s.editor.focus_index()).flatten());
    effect(move || {
        if let Some(at) = focus.get()
            && !untracked(|| drag.active())
        {
            rows.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
        }
    });
    drag.with_grips(
        view()
            .flex_1()
            .overflow_hidden()
            .accessibility_elements_hidden(move || contents_hidden(store))
            .child(
                list(
                    move || store.read_screen(|s| s.editor.rows().len()).unwrap_or(0),
                    move |at| item_row(store, kit, touch, size, at, focus),
                )
                .estimated_item_size(list_rows::pitch(size, ROW))
                .element_ref(&rows)
                .on_scroll(move |e: &ScrollEvent| drag.scrolled(*e))
                .flex_1(),
            ),
    )
}

fn name_sheet(store: OrganizationStore, kit: Kit, touch: TouchHook) -> View {
    panel_kit(
        kit,
        touch,
        KitSheet {
            label: tr("Display name").to_owned(),
            placeholder: name_placeholder(&placement(store)),
            keyboard: KeyboardType::Default,
            masked: false,
            current: Rc::new(move || {
                store
                    .read_screen(|s| s.editor.text.clone())
                    .flatten()
                    .unwrap_or_default()
            }),
            note: Rc::new(String::new),
            set: Rc::new(move |text: &str| store.set_text(text)),
            done: Rc::new(move || store.commit_text()),
            cancel: Rc::new(move || store.cancel_text()),
        },
    )
}

// Keep the renderer and its ownership callback explicit at the shell boundary.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layer(
    store: OrganizationStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    inline_layout: impl Fn() -> (f32, f32, f32) + Copy + 'static,
    #[cfg(feature = "mixed-screens")] slots: Option<OrganizationSlots>,
    #[cfg(feature = "mixed-screens")] own_page: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] bind: impl Fn(mixed::Model) + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    #[cfg(not(feature = "mixed-screens"))]
    let slots: Option<OrganizationSlots> = None;
    #[cfg(not(feature = "mixed-screens"))]
    let own_page = || false;
    #[cfg(feature = "mixed-screens")]
    let slots = slots.filter(|s| {
        s.header.get_untracked().is_some()
            && s.controls.get_untracked().is_some()
            && s.modal.get_untracked().is_some()
    });
    let page = move || {
        slots.is_some()
            && own_page()
            && matches!(
                placement(store),
                Placement::Groups
                    | Placement::Guide { .. }
                    | Placement::Panel(_)
                    | Placement::Screen
            )
    };
    when(
        move || store.is_open(),
        move || {
            #[cfg(feature = "mixed-screens")]
            if slots.is_some() {
                bind(mixed::Model::new(store, computed(covered), kit, size));
            }
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .child(when(page, move || {
                    let slots = slots?;
                    #[cfg(feature = "mixed-screens")]
                    provide_context(crate::wiring::navigation::popup_finish());
                    let finish = crate::kit::presentation::finish();
                    let panel = move || rgb(finish.panel(kit.with_theme(|t| t.background.panel)));
                    Some(
                        view()
                            .absolute()
                            .inset_0()
                            .test_id("organization-screen")
                            .accessibility_elements_hidden(covered)
                            .bg(move || rgb(finish.panel(kit.with_theme(|t| t.background.window))))
                            .items_center()
                            .pt_safe_area()
                            .child(
                                view()
                                    .test_id("organization-page")
                                    .w_full()
                                    .max_w(move || size.px(840.0))
                                    .flex_1()
                                    .min_h(px(0.))
                                    .bg(panel)
                                    .px(move || size.px(16.))
                                    .py(move || size.px(10.))
                                    .gap(move || size.px(8.))
                                    .child(slots.header.place(|s| s))
                                    .child(editor_rows(store, kit, touch, size))
                                    .child(slots.controls.place(|s| s)),
                            )
                            .child(mixed_modal(slots)),
                    )
                }))
                .child(when(
                    move || {
                        !page()
                            && matches!(
                                placement(store),
                                Placement::Groups | Placement::Guide { .. }
                            )
                    },
                    move || inline_order(store, kit, touch, size, covered, inline_layout, slots),
                ))
                .child(when(
                    move || !page() && matches!(placement(store), Placement::Panel(_)),
                    move || reorder_panel(store, kit, touch, size, covered, slots),
                ))
                .child(when(
                    move || matches!(placement(store), Placement::Sort(_)),
                    move || {
                        view()
                            .absolute()
                            .inset_0()
                            .test_id("organization-sort")
                            .accessibility_elements_hidden(covered)
                            .child(when(
                                move || {
                                    slots.is_none()
                                        && store
                                            .read_screen(|s| s.editor.sort_focus.is_some())
                                            .unwrap_or(false)
                                },
                                move || sort_sheet(store, kit, touch, size),
                            ))
                            .children(slots.map(mixed_modal))
                            .into_element()
                    },
                ))
                .child(when(
                    move || !page() && placement(store) == Placement::Screen,
                    move || {
                        if let Some(slots) = slots {
                            return ui_kit::screen_kit(kit, size)
                                .test_id("organization-screen")
                                .accessibility_elements_hidden(covered)
                                .child(slots.header.place(|s| s))
                                .child(editor_rows(store, kit, touch, size))
                                .child(slots.controls.place(|s| s))
                                .child(mixed_modal(slots))
                                .into_element();
                        }
                        ui_kit::screen_kit(kit, size)
                            .test_id("organization-screen")
                            .accessibility_elements_hidden(covered)
                            .child(
                                ui_kit::header_kit(
                                    kit,
                                    touch,
                                    size,
                                    move || {
                                        store
                                            .read_screen(screen_title)
                                            .unwrap_or(tr("Organize channels"))
                                    },
                                    move || {
                                        store.back();
                                    },
                                )
                                .accessibility_elements_hidden(move || contents_hidden(store)),
                            )
                            .child(
                                ui_kit::caption(size, move || {
                                    if reordering(store) {
                                        reorder_hint(store, kit)
                                    } else {
                                        store.read_screen(screen_caption).unwrap_or("")
                                    }
                                })
                                .accessibility_elements_hidden(move || contents_hidden(store)),
                            )
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.editor.items.is_empty())
                                        .unwrap_or(true)
                                },
                                move || {
                                    ui_kit::body(
                                        size,
                                        tr("This playlist has no items to organize."),
                                    )
                                    .accessibility_elements_hidden(move || contents_hidden(store))
                                },
                            ))
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.editor.mode == Mode::Visibility)
                                        .unwrap_or(false)
                                },
                                move || {
                                    view()
                                        .items_end()
                                        .px(move || size.px(list_rows::INSET))
                                        .child(ui_kit::caption(size, tr("Show in guide")))
                                },
                            ))
                            .child(editor_rows(store, kit, touch, size))
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.editor.mode == Mode::Visibility)
                                        .unwrap_or(false)
                                },
                                move || {
                                    view()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .accessibility_elements_hidden(move || {
                                            contents_hidden(store)
                                        })
                                        .child(ui_kit::action_kit(
                                            kit,
                                            touch,
                                            size,
                                            tr("Show all"),
                                            || false,
                                            0xFFFFFF,
                                            move || store.perform(Edit::ShowAll),
                                        ))
                                        .child(ui_kit::action_kit(
                                            kit,
                                            touch,
                                            size,
                                            tr("Hide all"),
                                            || false,
                                            0xFFFFFF,
                                            move || store.perform(Edit::HideAll),
                                        ))
                                },
                            ))
                            .child(when(
                                move || reordering(store) && store.view_meta().drag_editing,
                                move || {
                                    view()
                                        .items_end()
                                        .accessibility_elements_hidden(move || {
                                            contents_hidden(store)
                                        })
                                        .child(ui_kit::action_kit(
                                            kit,
                                            touch,
                                            size,
                                            tr("Done"),
                                            || false,
                                            0xFFFFFF,
                                            move || store.save_order(),
                                        ))
                                },
                            ))
                            .child(when(
                                move || confirming_order(store),
                                move || confirm_order_sheet(store, kit, touch, size),
                            ))
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.editor.action.is_some())
                                        .unwrap_or(false)
                                },
                                move || actions_sheet(store, kit, touch, size),
                            ))
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.bulk_visibility.is_some())
                                        .unwrap_or(false)
                                },
                                move || bulk_visibility_sheet(store, kit, touch, size),
                            ))
                            .child(when(
                                move || {
                                    store
                                        .read_screen(|s| s.editor.sort_focus.is_some())
                                        .unwrap_or(false)
                                },
                                move || sort_sheet(store, kit, touch, size),
                            ))
                            .into_element()
                    },
                ))
                .child(when(
                    move || {
                        slots.is_none()
                            && store
                                .read_screen(|s| s.editor.text.is_some())
                                .unwrap_or(false)
                    },
                    move || name_sheet(store, kit, touch).test_id("organization-name-sheet"),
                ))
                .child(when(
                    move || {
                        slots.is_some()
                            && matches!(
                                placement(store),
                                Placement::RenameGroup { .. } | Placement::RenameChannel { .. }
                            )
                    },
                    move || {
                        view()
                            .absolute()
                            .inset_0()
                            .pointer_events(PointerEvents::BoxNone)
                            .accessibility_elements_hidden(covered)
                            .children(slots.map(mixed_modal))
                    },
                ))
        },
    )
}
