//! Search and groups in one channel picker over the multiview session.
//! The portable picker owns selection, filtering and remote focus; the
//! guide's list and the persistent player surfaces stay in place.

use crate::guide::lists::entry_name;
use crate::kit::i18n::{tr, trf};

use iptv_core::guide::Schedule;
use iptv_nav::Action;
use iptv_presentation::channel_picker::{ChannelPicker, Pane};
use iptv_presentation::lists::{Entry, ListId, VisibleEntries};
use nsh_base::input;
use nsh_core::prelude::*;
use std::rc::Rc;

use crate::kit::fonts::CONDENSED;
use crate::kit::list_rows::{self, Mark, ROW, ROW_TWO};
use crate::kit::scale::Scale;
use crate::root::multiview::PickerCommand;
use crate::{clock, kit::ui_kit};

fn catalog(owner: Owner) -> Rc<dyn Schedule> {
    crate::root::multiview::picker_catalog(owner).unwrap_or_else(crate::schedule)
}

fn visible_entries(ui: nsh_core::prelude::Owner) -> VisibleEntries {
    crate::guide::lists::entries_in(ui, &*catalog(ui))
}

pub fn is_open(owner: Owner) -> bool {
    crate::root::multiview::picker_is_open(owner)
}

fn state<T>(owner: Owner, f: impl FnOnce(&ChannelPicker) -> T) -> Option<T> {
    crate::root::multiview::picker_state(owner).as_ref().map(f)
}

pub fn open(ui: nsh_core::prelude::Owner) {
    let catalog = crate::wiring::runtime_owner::schedule();
    let group = ListId::of(crate::root::guide::list_entry_untracked(ui), &*catalog);
    let channel = crate::playback::multiview::pick_from(ui).and_then(|c| catalog.channel_key(c));
    crate::root::multiview::picker_command(
        ui,
        PickerCommand::Open {
            group,
            channel,
            catalog,
        },
    );
    refresh(ui);
}

pub fn close(owner: Owner) {
    crate::root::multiview::picker_command(owner, PickerCommand::Close);
}

fn refresh_args(owner: Owner) -> (Vec<usize>, Vec<usize>, VisibleEntries) {
    let catalog = catalog(owner);
    let favorites = crate::guide::favorites::favorite_channels();
    let recent = crate::guide::favorites::recent_channels();
    let entries = crate::guide::lists::entries_in(owner, &*catalog);
    (favorites, recent, entries)
}

fn refresh(ui: nsh_core::prelude::Owner) {
    let (favorites, recent, entries) = refresh_args(ui);
    crate::root::multiview::picker_command(
        ui,
        PickerCommand::Refresh {
            favorites,
            recent,
            entries,
        },
    );
}

/// A new data generation keeps picker-local expansion by source identity.
/// Channel indices remain those of the shared catalog, so selecting a row
/// still routes playback to its current source and stream.
fn refresh_catalog(ui: nsh_core::prelude::Owner) {
    let current = crate::wiring::runtime_owner::schedule();
    crate::root::multiview::picker_command(ui, PickerCommand::SwapCatalog(current));
    refresh(ui);
}

fn type_query(ui: nsh_core::prelude::Owner, query: &str) {
    let (favorites, recent, entries) = refresh_args(ui);
    crate::root::multiview::picker_command(
        ui,
        PickerCommand::TypeQuery {
            query: query.to_owned(),
            favorites,
            recent,
            entries,
        },
    );
}

fn choose(ui: nsh_core::prelude::Owner, row: usize) {
    let key = state(ui, |p| p.channels().get(row).map(|c| c.key.clone())).flatten();
    if let Some(channel) =
        key.and_then(|key| crate::wiring::runtime_owner::schedule().find_channel(&key))
    {
        crate::root::multiview::picker_command(ui, PickerCommand::FocusRow(row));
        if crate::playback::multiview::picked(ui, channel) {
            close(ui);
        }
    } else {
        refresh_catalog(ui);
    }
}

fn group(ui: nsh_core::prelude::Owner, entry: usize, toggle: bool) {
    crate::root::multiview::picker_command(ui, PickerCommand::Group { entry, toggle });
    refresh(ui);
}

pub fn key(ui: nsh_core::prelude::Owner, action: Action) {
    match action {
        Action::MoveUp | Action::MoveDown | Action::PageUp | Action::PageDown => {
            let by = match action {
                Action::MoveUp => -1,
                Action::MoveDown => 1,
                Action::PageUp => -8,
                _ => 8,
            };
            let (favorites, recent, entries) = refresh_args(ui);
            crate::root::multiview::picker_command(
                ui,
                PickerCommand::Vertical {
                    by,
                    entries,
                    favorites,
                    recent,
                },
            );
        }
        Action::MoveLeft | Action::MoveRight => {
            let entries = visible_entries(ui);
            crate::root::multiview::picker_command(
                ui,
                PickerCommand::Horizontal {
                    right: action == Action::MoveRight,
                    entries,
                },
            );
        }
        Action::Select => match state(ui, |p| p.pane) {
            Some(Pane::Search) => crate::root::multiview::picker_command(ui, PickerCommand::Edit),
            Some(Pane::Clear) => type_query(ui, ""),
            Some(Pane::Close) => close(ui),
            Some(Pane::Channels) => {
                if let Some(row) = state(ui, ChannelPicker::row).flatten() {
                    choose(ui, row);
                }
            }
            Some(Pane::Groups) => {
                let catalog = catalog(ui);
                if let Some(entry) = state(ui, |p| p.entry(&*catalog)) {
                    if matches!(Entry::at(entry), Entry::Group(g) if catalog.group_is_playlist(g)) {
                        group(ui, entry, true);
                    } else {
                        crate::root::multiview::picker_command(ui, PickerCommand::Results);
                    }
                }
            }
            None => {}
        },
        Action::Back => {
            let (favorites, recent, entries) = refresh_args(ui);
            crate::root::multiview::picker_back(ui, &favorites, &recent, entries);
        }
        Action::OpenSearch => crate::root::multiview::picker_command(ui, PickerCommand::Edit),
        _ => {}
    }
}

fn focused(owner: Owner, pane: Pane) -> bool {
    state(owner, |p| p.pane == pane).unwrap_or(false)
}

pub fn layer(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    effect(move || {
        crate::root::shared::data_version(ui);
        if untracked(|| is_open(ui)) {
            untracked(|| refresh_catalog(ui));
        }
    });
    // A favorite starred, unstarred or moved elsewhere: the Favorites shown
    // follow, keeping the picker's selection.
    effect(move || {
        crate::root::shared::list_version(ui);
        untracked(|| {
            if is_open(ui) {
                refresh(ui);
            }
        });
    });
    let categories = computed(move || {
        crate::guide::lists::category_preferences(&crate::wiring::settings_wiring::read(ui))
    });
    effect(move || {
        categories.get();
        untracked(|| {
            if is_open(ui) {
                refresh(ui);
            }
        });
    });
    effect(move || {
        let picking = crate::root::multiview::picking_tracked(ui);
        if !picking && crate::root::multiview::picker_is_open_untracked(ui) {
            crate::root::multiview::picker_command(ui, PickerCommand::CloseOnly);
        }
    });
    when(move || is_open(ui), move || screen(ui))
}

fn screen(ui: nsh_core::prelude::Owner) -> impl IntoElement {
    let size = Scale::new();
    let rows = element_ref();
    let groups = element_ref();
    let row = computed(move || state(ui, ChannelPicker::row).flatten());
    let entry = computed(move || {
        crate::root::shared::data_version(ui);
        state(ui, |p| p.entry(&*catalog(ui))).unwrap_or(0)
    });
    // A touch scroll does not move selection. Changing the group or query must
    // reveal it again even when the selected channel still occupies the same
    // row (or a query keeps the exact same results).
    let scroll_target = computed(move || {
        crate::root::shared::data_version(ui);
        let catalog = catalog(ui);
        state(ui, |p| {
            let row = p.row()?;
            Some((
                ListId::of(p.entry(&*catalog), &*catalog),
                p.channels().get(row)?.key.clone(),
                p.query().to_owned(),
                row,
            ))
        })
        .flatten()
    });
    effect(move || {
        if let Some((_, _, _, row)) = scroll_target.get() {
            rows.scroll_to_index(row as u32, percentage(0.5), px(0.0), false);
        }
    });
    effect(move || {
        if let Some(position) = visible_entries(ui).position(entry.get()) {
            groups.scroll_to_index(position as u32, percentage(0.5), px(0.0), false);
        }
    });
    ui_kit::screen_kit(crate::root::chrome::kit(ui), size)
        .accessibility_elements_hidden(move || {
            crate::kit::overlay::Overlay::ChannelPicker.accessibility_covered(ui)
        })
        .test_id("multiview-picker")
        .child(header(ui, size))
        .child(ui_kit::caption(size, move || {
            if crate::root::chrome::keys_shown(ui) {
                tr("▲▼ move   ◀▶ groups / channels   OK choose   Back clear search or close")
            } else {
                tr("Choose a group or search its channels, then tap a channel")
            }
        }))
        .child(
            view().flex_row().flex_1().gap(move || size.px(20.0))
                .child(
                    view().w(move || size.px(240.0)).gap(move || size.px(8.0))
                        .child(ui_kit::heading(size, move || tr("Groups")))
                        .child(
                            virtual_list(
                                move || visible_entries(ui).len(),
                                move |at| group_row(ui, at, size, entry),
                            ).element_ref(&groups).estimated_item_size(list_rows::pitch(size, ROW)).flex_1(),
                        ),
                )
                .child(
                    view().flex_1().gap(move || size.px(8.0))
                        .child(ui_kit::heading(size, move || {
                            crate::root::shared::data_version(ui);
                            let catalog = catalog(ui);
                            state(ui, |p| {
                                let name = entry_name(p.entry(&*catalog), &*catalog);
                                trf(
                                    "{name} · {count, plural, one {# channel} other {# channels}}",
                                    &[("name", (&name).into()), ("count", p.channels().len().into())],
                                )
                            }).unwrap_or_default()
                        }))
                        .child(when(
                            move || state(ui, |p| p.channels().is_empty()).unwrap_or(false),
                            move || ui_kit::body(size, move || {
                                let catalog = catalog(ui);
                                let favorites = state(ui, |p| {
                                    ListId::of(p.entry(&*catalog), &*catalog) == ListId::Favorites
                                })
                                .unwrap_or(false);
                                if !state(ui, |p| p.query().trim().is_empty()).unwrap_or(true) {
                                    tr("No matching channels. Clear the search or choose another group.").to_owned()
                                } else if let Some(text) = favorites
                                    .then(crate::guide::missing_favorites::empty_list_text)
                                    .flatten()
                                {
                                    text
                                } else {
                                    tr("No channels in this group. Choose another group.").to_owned()
                                }
                            }),
                        ))
                        .child(
                            virtual_list(
                                move || state(ui, |p| p.channels().len()).unwrap_or(0),
                                move |at| channel_row(ui, at, size, row),
                            ).test_id("multiview-picker-channels").element_ref(&rows).estimated_item_size(list_rows::pitch(size, ROW_TWO)).flex_1(),
                        ),
                ),
        )
}

fn header(ui: nsh_core::prelude::Owner, size: Scale) -> impl IntoElement {
    let field = element_ref();
    let editing =
        computed(move || state(ui, |p| p.keyboard && p.pane == Pane::Search).unwrap_or(false));
    crate::kit::input::bind_field_focus(field, move || editing.get());
    crate::kit::keyboard::on_dismissed(
        move || editing.get(),
        move || crate::root::multiview::picker_command(ui, PickerCommand::KeyboardHidden),
    );
    let kit = crate::root::chrome::kit(ui);
    let touch = crate::root::chrome::touch_hook(ui);
    view()
        .flex_row()
        .items_center()
        .gap(move || size.px(12.0))
        .child(ui_kit::title(size, move || {
            if crate::root::multiview::pick_is_replace(ui) {
                tr("Change channel")
            } else {
                tr("Add screen")
            }
        }))
        .child(
            ui_kit::field(size, input())
                .element_ref(&field)
                .flex_1()
                .test_id("multiview-channel-search")
                .value(move || state(ui, |p| p.query().to_owned()).unwrap_or_default())
                .placeholder(move || tr("Search this group by channel or number"))
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .return_key_type(ReturnKeyType::Search)
                .bg(move || ui_kit::field_fill_on(kit, focused(ui, Pane::Search)))
                .border(move || size.px(2.0))
                .border_color(move || ui_kit::field_border_on(kit, focused(ui, Pane::Search)))
                .on_change(move |text: &str| type_query(ui, text))
                .on_submit(move |_: &str| {
                    crate::root::multiview::picker_command(ui, PickerCommand::Results)
                })
                .on_focus(move || crate::root::multiview::picker_command(ui, PickerCommand::Edit))
                .on_blur(move || {
                    crate::root::multiview::picker_command(ui, PickerCommand::KeyboardHidden)
                }),
        )
        .child(ui_kit::button_kit(
            kit,
            touch,
            size,
            tr("Clear"),
            move || focused(ui, Pane::Clear),
            move || type_query(ui, ""),
        ))
        .child(ui_kit::button_kit(
            kit,
            touch,
            size,
            tr("Close"),
            move || focused(ui, Pane::Close),
            move || close(ui),
        ))
}

fn group_row(
    ui: nsh_core::prelude::Owner,
    at: Position,
    size: Scale,
    entry: Memo<usize>,
) -> impl IntoElement {
    let visible = move || visible_entries(ui).entry(at.index());
    let selected = move || visible() == Some(entry.get());
    let mark = move || {
        Mark::of(
            crate::root::chrome::keys_shown(ui) && focused(ui, Pane::Groups) && selected(),
            selected(),
        )
    };
    let name = move || {
        visible().map_or_else(String::new, |entry| {
            crate::guide::lists::browser_entry_name(entry, &*catalog(ui))
        })
    };
    let expanded = move || crate::guide::lists::playlist_expanded(visible()?, &*catalog(ui));
    list_rows::row(size, ROW, mark)
        .flex_row()
        .items_center()
        .gap(move || size.px(8.0))
        .role(AccessibilityRole::Tab)
        .label(move || name().trim_start().to_owned())
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            expanded: expanded(),
            ..Default::default()
        })
        .on_press(move || {
            crate::root::chrome::touched(ui);
            if let Some(entry) = visible() {
                group(ui, entry, true);
            }
        })
        .child(
            list_rows::name(size, name)
                .flex_1()
                .text_color(move || mark().text()),
        )
        .child(when(
            move || expanded().is_some(),
            move || {
                list_rows::triangle(
                    size,
                    move || crate::guide::lists::playlist_arrow(expanded()),
                )
                .test_id("playlist-disclosure")
                .flex_shrink_0()
                .text_color(move || mark().text())
            },
        ))
}

fn channel_row(
    ui: nsh_core::prelude::Owner,
    at: Position,
    size: Scale,
    row: Memo<Option<usize>>,
) -> impl IntoElement {
    let channel = move || state(ui, |p| p.channels().get(at.index()).cloned()).flatten();
    let mark = move || {
        Mark::of(
            crate::root::chrome::keys_shown(ui)
                && focused(ui, Pane::Channels)
                && row.get() == Some(at.index()),
            false,
        )
    };
    list_rows::row(size, ROW_TWO, mark)
        .on_press(move || {
            crate::root::chrome::touched(ui);
            choose(ui, at.index());
        })
        .child(
            list_rows::name(size, move || {
                channel().map_or(String::new(), |c| format!("{}  {}", c.number, c.name))
            })
            .text_color(move || mark().text()),
        )
        .child(
            list_rows::second(
                size,
                move || {
                    let Some(channel) = channel() else {
                        return String::new();
                    };
                    let now = crate::root::guide::focus_now(ui);
                    let catalog = catalog(ui);
                    let program = catalog.program_at(channel.index, now);
                    format!(
                        "{}  {}",
                        clock(program.start),
                        crate::guide::listing_labels::listing(
                            catalog.listing(channel.index, program)
                        )
                    )
                },
                CONDENSED,
            )
            .text_color(move || mark().secondary()),
        )
}
