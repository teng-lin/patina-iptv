//! "Choose guide data…" (Long OK menu on a channel): which guide channel a
//! playlist channel shows, from the guide channels the stored guides list,
//! or tr("Automatic") (matched by id and name) or tr("No guide data"). A search
//! field narrows the list as one types; the filter shows every guide
//! channel or only those no channel uses.
//!
//! Remote: Up/Down (Page Up/Down) move, OK chooses (on the field: type,
//! with the keyboard), Back ends typing, then closes. Touch and mouse:
//! tap a row, tap the field to type; a tap beside the panel closes it.
//! Store: `stores::guide_assign`.

#[cfg(feature = "mixed-screens")]
pub(crate) mod mixed;

use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::LIST_ITEM;
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW_TWO};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::guide_assign::{GuideAssignStore, NowFact, RowFact};
use crate::tint;

const PANEL_W: f32 = 680.0;

#[cfg(any(test, not(all(patina_embedded_ui, feature = "mixed-screens"))))]
pub(crate) fn layer(
    store: GuideAssignStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.is_open(),
        move || {
            panel(store, kit, touch, covered, move |size| {
                (header(store, kit, size).into_element(), None)
            })
        },
    )
}

fn panel(
    store: GuideAssignStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    chrome: impl FnOnce(Scale) -> (AnyElement, Option<AnyElement>) + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    let (header, actions) = chrome(size);
    let first = if actions.is_some() {
        iptv_presentation::library::guide_assign::FIXED.len()
    } else {
        1
    };
    let focused = computed(move || store.focus_index());
    view()
        .accessibility_elements_hidden(covered)
        .absolute()
        .inset_0()
        .flex_row()
        // The guide stays visible, dimmed; a tap there closes.
        .child(view().flex_1().bg(tint(0x000000, 0x90)).on_press(move || {
            touch.notify();
            store.close();
        }))
        .child(
            view()
                .w(move || size.px(PANEL_W))
                .max_w(percentage(0.92))
                .pt_safe_area()
                .px(move || size.px(20.0))
                .py(move || size.px(16.0))
                .gap(move || size.px(8.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .child(header)
                .child(search_field(store, kit, size, focused))
                .child(actions)
                .child(list(store, kit, touch, size, focused, first)),
        )
}

fn format_now(fact: Option<NowFact>) -> String {
    match fact {
        None => String::new(),
        Some(NowFact::NoGuide) => tr("Now: no guide data (chosen by you)").to_owned(),
        Some(NowFact::Bound {
            name,
            source,
            is_override,
        }) => {
            let source = if source.is_empty() {
                tr("Guide data")
            } else {
                source.as_str()
            };
            let args = [("name", (&name).into()), ("source", source.into())];
            if is_override {
                trf("Now: {name} ({source}, chosen by you)", &args)
            } else {
                trf("Now: {name} ({source}, matched automatically)", &args)
            }
        }
        Some(NowFact::PendingOverride) => {
            tr("Now: chosen by you; shows after the next guide update").to_owned()
        }
        Some(NowFact::Unmatched) => tr("Now: no guide channel matches it").to_owned(),
    }
}

fn format_row_title(fact: Option<RowFact>) -> String {
    match fact {
        Some(RowFact::Filter { all: true, .. }) => tr("Showing every guide channel").to_owned(),
        Some(RowFact::Filter { all: false, .. }) => {
            tr("Showing only guide channels no channel uses").to_owned()
        }
        Some(RowFact::Automatic) => tr("Automatic").to_owned(),
        Some(RowFact::NoGuide) => tr("No guide data").to_owned(),
        Some(RowFact::Channel { name, .. }) => name,
        Some(RowFact::Search) | None => String::new(),
    }
}

// A missing name falls back to the EPG id. That title and the source/id
// detail line must stay in the native tree even when a row is recycled.
fn public_row_title(fact: Option<RowFact>) -> Option<String> {
    match fact {
        Some(RowFact::Channel {
            name, epg_channel, ..
        }) => (name.trim() != epg_channel.trim() && !name.contains(['/', '\\', '@', ':']))
            .then_some(name),
        other => Some(format_row_title(other)),
    }
}

fn format_row_detail(fact: Option<RowFact>) -> String {
    match fact {
        Some(RowFact::Filter { matches, .. }) => {
            trf("{count} shown · OK to switch", &[("count", matches.into())])
        }
        Some(RowFact::Automatic) => tr("Matched by its guide id and name").to_owned(),
        Some(RowFact::NoGuide) => tr("The guide shows no programs for it").to_owned(),
        Some(RowFact::Channel {
            epg_channel,
            source,
            assigned,
            ..
        }) => {
            if assigned {
                let args = [("id", (&epg_channel).into()), ("source", (&source).into())];
                trf("{id} · {source} · in use", &args)
            } else {
                format!("{epg_channel} · {source}")
            }
        }
        Some(RowFact::Search) | None => String::new(),
    }
}

fn title(store: GuideAssignStore) -> String {
    store
        .channel_name()
        .map(|name| trf("Guide data for {channel}", &[("channel", (&name).into())]))
        .unwrap_or_default()
}

fn hint(store: GuideAssignStore, kit: Kit) -> &'static str {
    match (store.is_busy(), kit.keys_shown()) {
        (true, _) => tr("Applying…"),
        (false, true) => tr("▲▼ move   OK choose   Back close"),
        (false, false) => tr("Tap the field to search, a row to choose it"),
    }
}

#[cfg(any(test, not(all(patina_embedded_ui, feature = "mixed-screens"))))]
fn header(store: GuideAssignStore, kit: Kit, size: Scale) -> impl IntoElement {
    let title = move || title(store);
    view()
        .gap(move || size.px(4.0))
        .child(ui_kit::title(size, title).label(title))
        .child(ui_kit::caption(size, move || format_now(store.now_fact())).number_of_lines(1))
        .child(ui_kit::caption(size, move || hint(store, kit)))
}

fn list(
    store: GuideAssignStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    focused: Memo<Option<usize>>,
    first: usize,
) -> impl IntoElement {
    let rows = element_ref();
    let count = move || store.row_count().saturating_sub(first);
    effect(move || {
        if let Some(i) = focused.get()
            && i >= first
            && kit.keys_shown()
        {
            rows.scroll_to_index((i - first) as u32, percentage(0.5), px(0.0), false);
        }
    });
    nsh_core::element::list(count, move |at| {
        row(store, kit, touch, size, at, focused, first)
    })
    .estimated_item_size(list_rows::pitch(size, ROW_TWO))
    .element_ref(&rows)
    .flex_1()
}

fn row(
    store: GuideAssignStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
    focused: Memo<Option<usize>>,
    first: usize,
) -> impl IntoElement {
    // A recycled cell takes another row: read its index each time.
    let index = move || at.index() + first;
    let current = computed(move || store.row_is_current(index()));
    let busy = computed(move || store.is_busy());
    let fact = computed(move || store.row_fact(index()));
    let title = computed(move || format_row_title(fact.get()));
    let detail = move || format_row_detail(fact.get());
    let mark =
        computed(move || Mark::of(focused.get() == Some(index()) && kit.keys_shown(), false));
    let public_title = computed(move || public_row_title(fact.get()));
    let native =
        move || ui_kit::label(size, move || title.get()).text_color(move || mark.get().text());
    let label = when(
        move || public_title.with(Option::is_some),
        move || {
            paint(
                move || DisplayRow {
                    role: "guide-assign-row".into(),
                    title: public_title.get().unwrap_or_default(),
                    focused: mark.get() == Mark::Focused,
                    selected: current.get(),
                    disabled: busy.get(),
                    font_size: size.text_px(LIST_ITEM).0,
                    ..Default::default()
                },
                native,
            )
        },
    )
    .otherwise(native);
    list_rows::row(size, ROW_TWO, move || mark.get())
        .role(AccessibilityRole::Option)
        .label(move || title.get())
        .accessibility_description(detail)
        .accessibility_state(move || AccessibilityState {
            selected: current.get(),
            ..Default::default()
        })
        .flex_row()
        .items_center()
        .justify_start()
        .gap(move || size.px(12.0))
        .on_press(move || {
            touch.notify();
            store.tap(index());
        })
        .child(
            view()
                .flex_1()
                .child(label)
                .child(ui_kit::detail(size, detail).text_color(move || mark.get().secondary())),
        )
        .child(
            ui_kit::caption(size, move || if current.get() { tr("Current") } else { "" })
                .text_color(move || match mark.get() {
                    Mark::Focused => Mark::Focused.text(),
                    _ => rgb(kit.with_theme(|t| t.accent.light)),
                }),
        )
}

/// The first row: the search field. OK on it (or a tap) types; Return
/// goes to the first match. Kept outside the virtualized list so scrolling
/// never recycles or unmounts its focus binding.
fn search_field(
    store: GuideAssignStore,
    kit: Kit,
    size: Scale,
    focused: Memo<Option<usize>>,
) -> impl IntoElement {
    let field = element_ref();
    let typing = computed(move || store.is_typing());
    crate::kit::input::bind_field_focus(field, move || typing.get());
    crate::kit::keyboard::on_dismissed(move || typing.get(), move || store.keyboard_hidden());
    view().h(move || size.px(ROW_TWO)).justify_center().child(
        ui_kit::field(size, input())
            .element_ref(&field)
            .value(move || store.query())
            .placeholder(tr("Search guide channels by name or id"))
            .auto_capitalize(AutoCapitalize::None)
            .auto_correct(false)
            .return_key_type(ReturnKeyType::Search)
            .bg(move || ui_kit::field_fill_on(kit, focused.get() == Some(0)))
            .border(move || size.px(2.0))
            .px(move || size.px(12.0))
            .py(move || size.px(ui_kit::FIELD_PAD_Y - 2.0))
            .border_color(move || ui_kit::field_border_on(kit, focused.get() == Some(0)))
            .on_change(move |text: &str| store.set_query(text))
            .on_submit(move |_: &str| store.submit())
            .on_focus(move || store.set_typing(true))
            .on_blur(move || store.set_typing(false)),
    )
}
