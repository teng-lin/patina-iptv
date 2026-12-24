//! Virtualized Settings rows shared by the panel and the pointer gesture probe.

use nsh_core::Checked;
use nsh_core::prelude::*;

use super::model::{Action, Model};
use super::{DIM_ALPHA, PANEL_ALPHA, WHITE};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, SANS, SECTION};
use crate::kit::i18n::trf;
use crate::kit::list_rows::{self, Mark, ROW, ROW_TWO};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::{self, HEADING_ROW};
use crate::stores::settings_screen::{
    PlaylistControl, SettingsRowKind, SettingsRowView, SettingsStore,
};
use crate::theme::{
    ERROR, ERROR_FOCUSED, LIST_TEXT, TEXT_DISABLED_ALPHA, VPN_CONNECTED, VPN_CONNECTED_FOCUSED,
};
use crate::tint;

pub(super) fn rows_list(
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
    model: Model,
    size: Scale,
) -> impl IntoElement {
    let list = element_ref();
    let rows = model.rows;
    let focused_row = computed(move || store.focused_row());
    let focused_control = computed(move || focused_row.get().and_then(|(_, control)| control));
    let focused_index = computed(move || {
        focused_row
            .get()
            .and_then(|(id, _)| rows.with(|r| r.iter().position(|row| row.id == Some(id))))
    });
    effect(move || {
        if let Some(i) = focused_index.get()
            && kit.keys_shown()
        {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let page = computed(move || {
        let first = rows.with(|items| items.first().and_then(|row| row.id));
        (store.current_page_key(), first)
    });
    effect(move || {
        page.get();
        list.scroll_to_index(0, percentage(0.0), px(0.0), false);
    });
    nsh_core::element::list(
        move || rows.with(Vec::len),
        move |at| {
            // Keep a press through metadata updates, but retire the whole
            // interactive row if the slot starts showing a different playlist.
            each(
                move || {
                    rows.with(|rows| {
                        rows.get(at.index())
                            .cloned()
                            .into_iter()
                            .collect::<Vec<_>>()
                    })
                },
                playlist_key,
                move |rendered, _| {
                    let current = move || {
                        let row = rendered.try_get()?;
                        rows.with(|rows| {
                            let now = rows.get(at.index())?;
                            (now.id == row.id && playlist_key(now) == playlist_key(&row))
                                .then_some(row)
                        })
                    };
                    row_view(
                        model,
                        kit,
                        touch,
                        rendered,
                        current,
                        at,
                        focused_index,
                        focused_control,
                        size,
                    )
                },
            )
        },
    )
    .estimated_item_size(list_rows::pitch(size, ROW))
    .element_ref(&list)
    .flex_1()
}

fn playlist_key(row: &SettingsRowView) -> Option<(i64, String)> {
    match &row.kind {
        SettingsRowKind::Playlist {
            id, incarnation, ..
        } => Some((*id, incarnation.clone()?)),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn row_view(
    model: Model,
    kit: Kit,
    touch: TouchHook,
    rendered: ReadSignal<SettingsRowView>,
    current: impl Fn() -> Option<SettingsRowView> + Copy + 'static,
    at: Position,
    focused_index: Memo<Option<usize>>,
    focused_control: Memo<Option<PlaylistControl>>,
    size: Scale,
) -> impl IntoElement {
    let row = move || rendered.try_get();
    let heading = move || row().is_some_and(|r| r.kind == SettingsRowKind::Heading);
    let lit = move || row().is_some_and(|r| r.lit);
    let focused = move || kit.keys_shown() && focused_index.get() == Some(at.index());
    let playlist = move || match row().map(|r| r.kind) {
        Some(SettingsRowKind::Playlist { id, enabled, .. }) => Some((id, enabled)),
        _ => None,
    };
    let mark = move || {
        Mark::of(
            focused()
                && matches!(
                    focused_control.get(),
                    None | Some(PlaylistControl::Visibility)
                ),
            false,
        )
    };
    let open_actions = move || {
        touch.notify();
        if let Some(row) = current() {
            model.apply(Action::Hold(row));
        }
    };
    let title = move || row().map_or_else(String::new, |r| r.title);
    let note = move || row().map_or_else(String::new, |r| r.note);
    let value = move || row().map_or_else(String::new, |r| r.value);
    let swatch = move || row().and_then(|r| r.swatch);
    let pitch = move || match row() {
        Some(r) if r.kind == SettingsRowKind::Heading => HEADING_ROW,
        Some(r) if r.note.is_empty() => ROW,
        None => ROW,
        _ => ROW_TWO,
    };
    let content = list_rows::row_with(size, pitch, mark)
        .flex_1()
        .role(move || match row().map(|r| r.kind) {
            Some(SettingsRowKind::Heading) => AccessibilityRole::Header,
            Some(SettingsRowKind::Playlist { .. }) => AccessibilityRole::Checkbox,
            Some(SettingsRowKind::Switch { .. }) => AccessibilityRole::Switch,
            _ => AccessibilityRole::Button,
        })
        .accessible(true)
        .label(move || {
            [title(), value(), note()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .accessibility_state(move || {
            let checked = |on: bool| Some(if on { Checked::True } else { Checked::False });
            match row() {
                None => AccessibilityState::default(),
                Some(r) => match r.kind {
                    SettingsRowKind::Heading => AccessibilityState::default(),
                    SettingsRowKind::Playlist { enabled, .. } => AccessibilityState {
                        checked: checked(enabled),
                        ..Default::default()
                    },
                    SettingsRowKind::Switch { on } => AccessibilityState {
                        disabled: !r.lit,
                        checked: checked(on),
                        ..Default::default()
                    },
                    SettingsRowKind::Button => AccessibilityState {
                        disabled: !r.lit,
                        ..Default::default()
                    },
                },
            }
        })
        .flex_row()
        .items_center()
        .justify_start()
        .gap(move || size.px(12.0))
        .on_press(move || {
            touch.notify();
            if let Some(row) = current() {
                model.apply(Action::Row(row, None));
            }
        })
        .on_long_press(open_actions)
        .on_context_menu(move |_: &nsh_core::ContextMenuEvent| open_actions())
        .child(ui_kit::playlist_checkbox_kit(
            kit,
            size,
            move || playlist().is_some(),
            move || playlist().is_some_and(|(_, enabled)| enabled),
            mark,
        ))
        .child(
            view()
                .flex_1()
                .child(
                    list_rows::name(size, title)
                        .pt(move || size.px(if heading() { 8.0 } else { 0.0 }))
                        .text_size(move || {
                            size.text_px(if heading() { SECTION } else { LIST_ITEM })
                        })
                        .text_color(move || match (heading(), mark(), lit()) {
                            (true, _, _) => ui_kit::secondary(),
                            (false, Mark::Focused, true) => Mark::Focused.text(),
                            (false, Mark::Focused, false) => Mark::Focused.disabled(),
                            (false, _, true) => rgb(LIST_TEXT),
                            (false, _, false) => tint(WHITE, DIM_ALPHA),
                        }),
                )
                .child(when(
                    move || !note().is_empty(),
                    move || ui_kit::detail(size, note).text_color(move || mark().secondary()),
                )),
        )
        .child(
            view()
                .w(move || size.px(16.0))
                .h(move || size.px(16.0))
                .rounded(px(3.0))
                .border(px(1.0))
                .border_color(move || mark().text())
                .bg(move || swatch().map_or(tint(WHITE, 0), rgb))
                .opacity(move || if swatch().is_some() { 1.0_f32 } else { 0.0 }),
        )
        .child(list_rows::second(size, value, SANS).text_color(move || {
            let v = value();
            if v.starts_with('✓') {
                return match mark() {
                    Mark::Focused => rgb(VPN_CONNECTED_FOCUSED),
                    _ => rgb(VPN_CONNECTED),
                };
            }
            if v.starts_with('✕') {
                return match mark() {
                    Mark::Focused => rgb(ERROR_FOCUSED),
                    _ => rgb(ERROR),
                };
            }
            match (mark(), lit()) {
                (Mark::Focused, true) => Mark::Focused.text(),
                (_, true) => rgb(kit.with_theme(|t| t.accent.light)),
                (Mark::Focused, false) => Mark::Focused.disabled(),
                (_, false) => tint(WHITE, TEXT_DISABLED_ALPHA),
            }
        }));
    view().flex_row().items_center().child(content).child(when(
        move || playlist().is_some(),
        move || {
            let side = move || size.whole(32.0);
            let inset = move || px((ui_kit::TOUCH - side()) / 2.0);
            let button = move |control, icon, label: fn(&str) -> String| {
                let focused = move || focused() && focused_control.get() == Some(control);
                ui_kit::round_button(
                    side,
                    move || {
                        if focused() {
                            Mark::Focused.bg()
                        } else {
                            tint(kit.with_theme(|t| t.background.panel), PANEL_ALPHA)
                        }
                    },
                    move || {
                        if focused() {
                            Mark::Focused.text()
                        } else {
                            rgb(WHITE)
                        }
                    },
                    icon,
                    move || label(&title()),
                    move || {
                        touch.notify();
                        if let Some(row) = current() {
                            model.apply(Action::Row(row, Some(control)));
                        }
                    },
                )
                .accessibility_state(move || AccessibilityState {
                    selected: focused(),
                    ..Default::default()
                })
                .mx(inset)
            };
            view()
                .flex_row()
                .items_center()
                .child(button(
                    PlaylistControl::More,
                    ui_kit::icons::Icon::More,
                    |name| trf("More options for {name}", &[("name", name.into())]),
                ))
                .child(
                    button(
                        PlaylistControl::Delete,
                        ui_kit::icons::Icon::Trash,
                        |name| trf("Delete “{name}”", &[("name", name.into())]),
                    )
                    .test_id("settings-delete-playlist"),
                )
        },
    ))
}

#[cfg(test)]
pub(crate) fn probe_rows(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    view()
        .test_id("settings-content")
        .flex_1()
        .flex_row()
        .child(rows_list(
            store,
            kit,
            touch,
            Model::mount(store),
            Scale::new(),
        ))
}
