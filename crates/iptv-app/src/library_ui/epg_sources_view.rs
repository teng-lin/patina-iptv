//! One playlist’s Guide data page.
//!
//! Pure view over [`EpgSourcesStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_epg::FeedId;
use iptv_presentation::library::epg_sources as state;
use nsh_core::Checked;
use nsh_core::prelude::*;

mod words;

use state::{Act, Item, Layer};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{CAPTION, LIST_ITEM, LIST_SECONDARY};
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW_TWO};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit::entry;
use crate::kit::ui_kit::{self, ERROR, ROW_THREE, TOUCH};
use crate::stores::epg_sources::{EpgSourcesStore, GuideStatusFact};
use crate::theme::{LIST_TEXT, RADIUS, RESTING_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;
const CARD_W: f32 = 660.0;

fn mark(kit: Kit, focused: bool) -> Mark {
    Mark::of(focused && kit.keys_shown(), false)
}

fn time_label(store: EpgSourcesStore, now: i64, at: i64) -> String {
    iptv_presentation::clock::label(
        at,
        now,
        |unix| store.local_offset_minutes(unix),
        crate::kit::i18n::clock_style(),
    )
}

fn contents_hidden(store: EpgSourcesStore) -> bool {
    store
        .view()
        .is_some_and(|v| v.editing_kind.is_some() || v.layer != Layer::List)
}

pub(crate) fn layer(
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let editing = computed(move || store.view().is_some_and(|v| v.editing_kind.is_some()));
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            ui_kit::screen_kit(kit, size)
                .test_id("guide-sources-screen")
                .accessibility_elements_hidden(covered)
                .child(
                    header(store, kit, touch, size)
                        .accessibility_elements_hidden(move || contents_hidden(store)),
                )
                .child(
                    ui_kit::caption(size, move || hint(store, kit))
                        .accessibility_elements_hidden(move || contents_hidden(store)),
                )
                .child(when(
                    move || store.view().is_some_and(|v| v.notice.is_some()),
                    move || {
                        ui_kit::body(size, move || {
                            store
                                .view()
                                .and_then(|v| v.notice.map(words::notice))
                                .unwrap_or_default()
                        })
                        .accessibility_elements_hidden(move || contents_hidden(store))
                        .text_color(rgb(ERROR))
                    },
                ))
                .child(list(store, kit, touch, size))
                .child(sheet(store, kit, touch, size))
                .child(when(
                    move || editing.get(),
                    move || edit_sheet(store, kit, touch, size),
                ))
        },
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) type GuideSourcesSlots = (Prop<Option<Slot>>, Prop<Option<Slot>>);

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    slots: Option<GuideSourcesSlots>,
    bind: impl Fn(model::Model) + Copy + 'static,
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    if let Some((header_slot, modal_slot)) = slots {
        let editing = computed(move || store.view().is_some_and(|v| v.editing_kind.is_some()));
        let size = Scale::new();
        return when(
            move || header_slot.get().is_some() && modal_slot.get().is_some() && store.is_open(),
            move || {
                let covered_memo = computed(covered);
                let back_controls = computed(move || kit.back_controls());
                let keys_shown = computed(move || kit.keys_shown());
                bind(model::Model::mount(
                    store,
                    covered_memo,
                    back_controls,
                    keys_shown,
                ));
                ui_kit::screen_kit(kit, size)
                    .test_id("guide-sources-screen")
                    .accessibility_elements_hidden(covered)
                    .child(
                        view()
                            .accessibility_elements_hidden(move || contents_hidden(store))
                            .child(header_slot.place(|s| s)),
                    )
                    .child(list(store, kit, touch, size))
                    .child(reuse_sheet(store, kit, touch, size))
                    .child(
                        view()
                            .absolute()
                            .inset_0()
                            .pointer_events(PointerEvents::BoxNone)
                            .accessibility_elements_hidden(move || editing.get())
                            .child(modal_slot.place(|s| {
                                s.absolute()
                                    .inset_0()
                                    .pointer_events(PointerEvents::BoxNone)
                            })),
                    )
                    .child(when(
                        move || editing.get(),
                        move || edit_sheet(store, kit, touch, size),
                    ))
            },
        )
        .otherwise(move || layer(store, kit, touch, covered))
        .into_element();
    }
    layer(store, kit, touch, covered).into_element()
}

pub(super) fn hint_for(keys_shown: bool, layer: Layer) -> &'static str {
    match (keys_shown, layer) {
        (true, Layer::List) => {
            tr("▲▼ choose   OK actions   Back close   The first source with a channel wins")
        }
        (true, Layer::Reuse { .. }) => tr("▲▼ choose   OK add   Back cancel"),
        (true, Layer::Actions { .. }) => {
            tr("▲▼ choose   OK do it   ◀▶ shift times   Back close the sheet")
        }
        (true, Layer::Confirm { .. } | Layer::Clear { .. }) => {
            tr("▲▼ choose   OK confirm   Back keep it")
        }
        (false, _) => {
            tr("Tap a source for what you can do with it. The first source with a channel wins")
        }
    }
}

fn hint(store: EpgSourcesStore, kit: Kit) -> &'static str {
    let layer = store.view().map(|v| v.layer).unwrap_or(Layer::List);
    hint_for(kit.keys_shown(), layer)
}

fn header(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let name = move || {
        store.view().and_then(|v| v.playlist_name).map_or_else(
            || tr("Guide data").to_owned(),
            |n| trf("Guide data · {playlist}", &[("playlist", (&n).into())]),
        )
    };
    ui_kit::header_kit(kit, touch, size, name, move || store.close())
}

fn list(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let rows = element_ref();
    let count = move || store.view().map(|v| v.items_len).unwrap_or(0);
    let focused_index = computed(move || store.view().and_then(|v| v.focused_index));
    effect(move || {
        if let Some(i) = focused_index.get()
            && kit.keys_shown()
        {
            rows.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    // Rows are keyed by what they show, so a row keeps its node while the
    // list is read again (a source added or gone moves the rows after it):
    // a press on the node that showed "Update the guide now" reaches that
    // row's press, which reads the item at the row's place now (A-48).
    nsh_core::element::list(count, move |at| {
        untracked(move || row(store, kit, touch, size, at, focused_index))
    })
    .key_at(move |i| row_key(store.item_at(i).map(|(item, _)| item)))
    .test_id("guide-data-list")
    .accessibility_elements_hidden(move || contents_hidden(store))
    .estimated_item_size(list_rows::pitch(size, ROW_THREE))
    .element_ref(&rows)
    .flex_1()
}

fn update_status_text(store: EpgSourcesStore, status: GuideStatusFact, now: i64) -> (String, bool) {
    match status {
        GuideStatusFact::Updating => (tr("Updating…").to_owned(), false),
        GuideStatusFact::Updated { at, channels } => (
            trf(
                "{count, plural, one {Last update {when} · # channel with a guide} \
                 other {Last update {when} · # channels with a guide}}",
                &[
                    ("when", (&time_label(store, now, at)).into()),
                    ("count", channels.into()),
                ],
            ),
            false,
        ),
        GuideStatusFact::Failed { at } => (
            trf(
                "The last update {when} did not load every source",
                &[("when", (&time_label(store, now, at)).into())],
            ),
            true,
        ),
        GuideStatusFact::NotDownloaded => (tr("Not downloaded yet").to_owned(), false),
    }
}

/// A row's identity in the list: what it shows (a source by its feed).
fn row_key(item: Option<Item>) -> (u8, u32) {
    match item {
        Some(Item::Source(feed)) => (0, feed.0),
        Some(Item::Add) => (1, 0),
        Some(Item::Reuse) => (2, 0),
        Some(Item::Update) => (3, 0),
        Some(Item::Inspect) => (4, 0),
        Some(Item::Clear) => (5, 0),
        None => (u8::MAX, 0),
    }
}

fn row(
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
    focused_index: Memo<Option<usize>>,
) -> impl IntoElement {
    // The row's place follows its item (the list is keyed by item), so
    // reading the item at the place gives what this row shows.
    let index = move || at.index();
    let item_and_line = move || store.item_at(index());
    let action_title = move |action: Item| match action {
        Item::Add => tr("+ Add a guide source").to_owned(),
        Item::Reuse => tr("+ Use an existing guide source").to_owned(),
        Item::Update => {
            if store
                .view()
                .is_some_and(|v| matches!(v.update_status, GuideStatusFact::Failed { .. }))
            {
                tr("Retry").to_owned()
            } else {
                tr("Update the guide now").to_owned()
            }
        }
        Item::Clear => tr("Delete stored guide data").to_owned(),
        Item::Inspect => tr("Inspect guide coverage").to_owned(),
        _ => String::new(),
    };
    let action_summary = |action: Item| match action {
        Item::Add => tr("An XMLTV link (.xml or .xml.gz)").to_owned(),
        Item::Reuse => tr("Pick a guide source already added to another playlist").to_owned(),
        Item::Update => tr("Downloads every source switched on").to_owned(),
        Item::Inspect => tr("Compare guide channels and program samples").to_owned(),
        Item::Clear => {
            tr("Delete this playlist’s stored programs; keep its channels and guide sources")
                .to_owned()
        }
        _ => String::new(),
    };
    let title = move || match item_and_line() {
        Some((_, Some(l))) => format!("{}.  {}", index() + 1, words::title(&l.source)),
        Some((action, None)) => action_title(action),
        None => String::new(),
    };
    let summary = move || match item_and_line() {
        Some((_, Some(l))) => words::origin(&l.source),
        Some((action, None)) => action_summary(action),
        None => String::new(),
    };
    let status = move || match item_and_line() {
        Some((_, Some(l))) => {
            let now = store.wall_unix();
            words::status(&l, |at| time_label(store, now, at))
        }
        Some((Item::Update, None)) => store
            .update_status()
            .map(|(st, now)| update_status_text(store, st, now))
            .unwrap_or_else(|| (String::new(), false)),
        _ => (String::new(), false),
    };
    let switched = move || match item_and_line() {
        Some((_, Some(l))) if l.source.enabled => tr("On").to_owned(),
        Some((_, Some(_))) => tr("Off").to_owned(),
        _ => String::new(),
    };
    let enabled = move || match item_and_line() {
        Some((_, Some(l))) => l.source.enabled,
        _ => true,
    };
    let mark = move || mark(kit, focused_index.get() == Some(index()));
    let is_source = move || matches!(item_and_line(), Some((_, Some(_))));
    let is_on = move || matches!(item_and_line(), Some((_, Some(l))) if l.source.enabled);
    list_rows::row(size, ROW_THREE, mark)
        .label(move || {
            [title(), summary(), status().0, switched()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .test_id("guide-source-row")
        .role(move || {
            if is_source() {
                AccessibilityRole::Switch
            } else {
                AccessibilityRole::Button
            }
        })
        .accessibility_state(move || AccessibilityState {
            checked: if is_source() {
                Some(if is_on() {
                    Checked::True
                } else {
                    Checked::False
                })
            } else {
                None
            },
            ..Default::default()
        })
        .flex_row()
        .items_center()
        .justify_start()
        .gap(move || size.px(14.0))
        .on_press(move || {
            touch.notify();
            if let Some((shown, _)) = untracked(item_and_line) {
                store.tap_item(shown);
            }
        })
        .child(
            view()
                .flex_1()
                // Even a masked origin can contain a path. Keep the source's
                // title and origin native, including when a cell is recycled.
                .child(
                    when(is_source, move || {
                        view()
                            .child(ui_kit::label(size, title).text_color(move || {
                                match (mark(), enabled()) {
                                    (Mark::Focused, true) => Mark::Focused.text(),
                                    (Mark::Focused, false) => Mark::Focused.disabled(),
                                    (_, true) => rgb(LIST_TEXT),
                                    (_, false) => tint(WHITE, 0x80),
                                }
                            }))
                            .child(
                                ui_kit::detail(size, summary)
                                    .text_color(move || mark().secondary()),
                            )
                    })
                    .otherwise(move || {
                        paint(
                            move || {
                                let action = item_and_line()
                                    .and_then(|(item, line)| line.is_none().then_some(item));
                                DisplayRow {
                                    role: "guide-source-action".into(),
                                    title: action.map(action_title).unwrap_or_default(),
                                    detail: action.map(action_summary).unwrap_or_default(),
                                    destructive: matches!(action, Some(Item::Clear)),
                                    focused: mark() == Mark::Focused,
                                    font_size: size.text_px(LIST_ITEM).0,
                                    detail_size: size.text_px(LIST_SECONDARY).0,
                                    ..Default::default()
                                }
                            },
                            move || {
                                view()
                                    .child(
                                        ui_kit::label(size, title)
                                            .text_color(move || mark().text()),
                                    )
                                    .child(
                                        ui_kit::detail(size, summary)
                                            .text_color(move || mark().secondary()),
                                    )
                            },
                        )
                    }),
                )
                .child(paint(
                    move || {
                        let (title, destructive) = status();
                        DisplayRow {
                            role: "guide-source".into(),
                            title,
                            destructive,
                            focused: mark() == Mark::Focused,
                            selected: is_on(),
                            disabled: !enabled(),
                            font_size: size.text_px(CAPTION).0,
                            ..Default::default()
                        }
                    },
                    move || {
                        ui_kit::caption(size, move || status().0)
                            .number_of_lines(1)
                            .text_color(move || match (status().1, mark()) {
                                (true, Mark::Focused) => rgb(ui_kit::ERROR_FOCUSED),
                                (true, _) => rgb(ERROR),
                                (false, m) => m.secondary(),
                            })
                    },
                )),
        )
        .child(paint(
            move || DisplayRow {
                role: "guide-source-switch".into(),
                title: switched(),
                focused: mark() == Mark::Focused,
                selected: is_on(),
                disabled: !enabled(),
                font_size: size.text_px(LIST_SECONDARY).0,
                ..Default::default()
            },
            move || {
                list_rows::second(size, switched, crate::kit::fonts::SANS).text_color(
                    move || match (mark(), enabled()) {
                        (Mark::Focused, _) => Mark::Focused.text(),
                        (_, true) => rgb(kit.with_theme(|t| t.accent.light)),
                        (_, false) => ui_kit::secondary(),
                    },
                )
            },
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet2 {
    Reuse,
    Actions,
    Confirm,
    Clear,
}

#[cfg(feature = "mixed-screens")]
fn reuse_sheet(
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let open = computed(move || matches!(store.view().map(|v| v.layer), Some(Layer::Reuse { .. })));
    dynamic(move || {
        let shown = open.get();
        untracked(move || {
            if shown {
                backdrop(
                    store,
                    touch,
                    reuse_card(store, kit, touch, size).into_element(),
                )
            } else {
                view()
            }
        })
    })
}

fn sheet(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let open = computed(move || match store.view().map(|v| v.layer) {
        Some(Layer::Reuse { .. }) => Some((Sheet2::Reuse, FeedId(0))),
        Some(Layer::Actions { feed, .. }) => Some((Sheet2::Actions, feed)),
        Some(Layer::Confirm { feed, .. }) => Some((Sheet2::Confirm, feed)),
        Some(Layer::Clear { .. }) => Some((Sheet2::Clear, FeedId(0))),
        Some(Layer::List) | None => None,
    });
    dynamic(move || {
        let shown = open.get();
        untracked(move || match shown {
            Some((Sheet2::Reuse, _)) => backdrop(
                store,
                touch,
                reuse_card(store, kit, touch, size).into_element(),
            ),
            Some((Sheet2::Actions, feed)) => backdrop(
                store,
                touch,
                actions_card(store, kit, touch, size, feed).into_element(),
            ),
            Some((Sheet2::Confirm, feed)) => backdrop(
                store,
                touch,
                confirm_card(store, kit, touch, size, feed).into_element(),
            ),
            Some((Sheet2::Clear, _)) => backdrop(
                store,
                touch,
                clear_card(store, kit, touch, size).into_element(),
            ),
            None => view(),
        })
    })
}

fn backdrop(store: EpgSourcesStore, touch: TouchHook, card: AnyElement) -> View {
    view()
        .accessibility_elements_hidden(move || {
            store.view().is_some_and(|v| v.editing_kind.is_some())
        })
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(tint(0x000000, 0xA0))
                .on_press(move || {
                    touch.notify();
                    store.dismiss_sheet();
                }),
        )
        .child(card)
}

fn card(kit: Kit, size: Scale) -> View {
    ui_kit::card_kit(kit, size, CARD_W)
        .gap(move || size.px(6.0))
        .on_press(|| {})
}

fn step(
    store: EpgSourcesStore,
    touch: TouchHook,
    size: Scale,
    label: &'static str,
    feed: FeedId,
    dir: i32,
) -> impl IntoElement {
    view()
        .w(move || size.px(TOUCH))
        .h(move || size.px(TOUCH - 4.0))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .bg(tint(WHITE, RESTING_ALPHA * 2))
        .on_press(move || {
            touch.notify();
            store.shift(feed, dir);
        })
        .child(ui_kit::label(size, label))
}

fn reuse_card(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let choices = computed(move || store.reusable_sources());
    let scrolling = ui_kit::FocusScroll::new();
    let choice_row = move |(index, source): (usize, iptv_library::ReusableGuideSource)| {
        let focused = move || {
            store
                .view()
                .is_some_and(|v| v.layer == Layer::Reuse { focus: index })
        };
        let mark = move || mark(kit, focused());
        let title = words::reusable_title(&source);
        let subtitle = words::reusable_origin(&source);
        let spoken = format!("{title}, {subtitle}");
        let row = list_rows::row(size, ROW_TWO, mark)
            .role(AccessibilityRole::Button)
            .accessible(true)
            .label(spoken)
            .on_press(move || {
                touch.notify();
                store.pick_reusable(index);
            })
            .child(ui_kit::label(size, title).text_color(move || mark().text()))
            .child(
                ui_kit::detail(size, subtitle)
                    .number_of_lines(1)
                    .text_color(move || mark().secondary()),
            );
        scrolling.control(row, focused)
    };
    card(kit, size)
        .test_id("guide-source-reuse")
        .max_h(percentage(0.95))
        .child(ui_kit::title(size, tr("Use an existing guide source")))
        .child(ui_kit::body(
            size,
            tr("Choose a guide source from another playlist to use here."),
        ))
        .child(view().h(move || size.px(6.0)))
        .child(
            scrolling
                .view()
                .test_id("guide-source-reuse-scroll")
                .max_h(move || {
                    px((crate::kit::viewport::size().height.0 * 0.67).min(size.text_scaled(440.0)))
                })
                .child(dynamic(move || {
                    view().children(choices.get().into_iter().enumerate().map(choice_row))
                })),
        )
}

fn actions_card(
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    feed: FeedId,
) -> impl IntoElement {
    let acts = computed(move || {
        store
            .line_and_acts(feed)
            .map(|(_, acts)| acts)
            .unwrap_or_default()
    });
    let scrolling = ui_kit::FocusScroll::new();
    let act_row = move |act: Act| {
        let focused = move || {
            store
                .view()
                .is_some_and(|v| v.layer == Layer::Actions { feed, focus: act })
        };
        let label = move || {
            store
                .line_and_acts(feed)
                .map(|(l, _)| words::act(act, &l.source))
                .unwrap_or_default()
        };
        let color = if act == Act::Remove { ERROR } else { WHITE };
        let row = ui_kit::action_kit(kit, touch, size, label, focused, color, move || {
            store.act(feed, act);
        });
        let row = if act == Act::Shift {
            row.flex_row()
                .items_center()
                .justify_start()
                .gap(move || size.px(8.0))
                .child(view().flex_1())
                .child(step(store, touch, size, "−", feed, -1))
                .child(step(store, touch, size, "+", feed, 1))
        } else {
            row
        };
        scrolling.control(row, focused)
    };
    card(kit, size)
        .test_id("guide-source-actions")
        .max_h(percentage(0.95))
        .h(move || px((crate::kit::viewport::size().height.0 * 0.95).min(size.text_scaled(600.0))))
        .child(ui_kit::title(size, move || {
            store
                .line_and_acts(feed)
                .map(|(l, _)| words::title(&l.source))
                .unwrap_or_default()
        }))
        .child(
            ui_kit::body(size, move || {
                store
                    .line_and_acts(feed)
                    .map(|(l, _)| words::origin(&l.source))
                    .unwrap_or_default()
            })
            .number_of_lines(1),
        )
        .child(
            ui_kit::body(size, move || {
                let now = store.wall_unix();
                store
                    .line_and_acts(feed)
                    .map(|(l, _)| words::status(&l, |at| time_label(store, now, at)).0)
                    .unwrap_or_default()
            })
            .number_of_lines(1),
        )
        .child(view().h(move || size.px(6.0)))
        .child(
            scrolling
                .view()
                .test_id("guide-source-actions-scroll")
                .flex_1()
                .child(dynamic(move || {
                    view().children(acts.get().into_iter().map(act_row))
                })),
        )
}

fn clear_message() -> &'static str {
    tr(
        "The stored programs from every guide source of this playlist are deleted. Channels, guide sources and other playlists are kept. The guide stays empty until it is downloaded again.",
    )
}

fn clear_card(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let name = store
        .view()
        .and_then(|v| v.playlist_name)
        .unwrap_or_default();
    let focused = move |confirm| {
        move || {
            store
                .view()
                .is_some_and(|v| v.layer == Layer::Clear { confirm })
        }
    };
    card(kit, size)
        .child(ui_kit::title(
            size,
            trf(
                "Delete guide data for “{playlist}”?",
                &[("playlist", (&name).into())],
            ),
        ))
        .child(ui_kit::body(size, clear_message()))
        .child(ui_kit::action_kit(
            kit,
            touch,
            size,
            tr("Cancel"),
            focused(false),
            WHITE,
            move || store.confirm_clear(false),
        ))
        .child(ui_kit::action_kit(
            kit,
            touch,
            size,
            tr("Delete"),
            focused(true),
            ERROR,
            move || store.confirm_clear(true),
        ))
}

fn confirm_card(
    store: EpgSourcesStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    feed: FeedId,
) -> impl IntoElement {
    let (title, body) = store
        .line_and_acts(feed)
        .map(|(l, _)| {
            (
                trf(
                    "Remove “{name}”?",
                    &[("name", (&words::title(&l.source)).into())],
                ),
                words::remove_consequences(&l.source),
            )
        })
        .unwrap_or_default();
    let focused = move |remove: bool| {
        move || {
            store
                .view()
                .is_some_and(|v| v.layer == Layer::Confirm { feed, remove })
        }
    };
    card(kit, size)
        .child(ui_kit::title(size, title))
        .child(ui_kit::body(size, body))
        .child(view().h(move || size.px(8.0)))
        .child(ui_kit::action_kit(
            kit,
            touch,
            size,
            tr("Keep it"),
            focused(false),
            WHITE,
            move || store.confirm_remove(feed, false),
        ))
        .child(ui_kit::action_kit(
            kit,
            touch,
            size,
            tr("Remove"),
            focused(true),
            ERROR,
            move || store.confirm_remove(feed, true),
        ))
}

fn edit_sheet(store: EpgSourcesStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let field = element_ref();
    let kind = computed(move || store.view().and_then(|v| v.editing_kind));
    effect(move || {
        if kind.get().is_some() {
            field.focus();
        }
    });
    let words = move || kind.get().map(|k| words::sheet(&k)).unwrap_or(("", ""));
    let url = move || {
        !matches!(
            kind.get(),
            Some(state::EditKind::AddName { .. } | state::EditKind::Rename(_))
        )
    };
    let current = move || store.view().map(|v| v.editing_text).unwrap_or_default();
    let (outer, card) = entry::frame_kit(kit, size);
    outer.child(
        card.child(ui_kit::title(size, move || words().0))
            .child(
                entry::sheet_field_kit(kit, size)
                    .element_ref(&field)
                    .value(current)
                    .on_change(move |t: &str| store.set_text(t))
                    .on_submit(move |_: &str| store.commit_edit())
                    .auto_focus(true)
                    .keyboard_type(move || {
                        if url() {
                            KeyboardType::Url
                        } else {
                            KeyboardType::Default
                        }
                    })
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .placeholder(move || words().1.to_owned()),
            )
            .child(entry::sheet_buttons_kit(
                kit,
                touch,
                size,
                move || store.cancel_edit(),
                move || store.commit_edit(),
            )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, ThemeFacts};
    use crate::stores::epg_sources::{EpgSourcesHooks, EpgSourcesStore};
    use crate::stores::fakes::epg_sources::{FakeEpgSourcesPort, FakeEpgSourcesState};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use iptv_library::{SourceId, SourceLine};
    use nsh_core::{EventKind, EventPayload};
    use std::rc::Rc;

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let waker = std::task::Waker::noop();
            let _ = task
                .as_mut()
                .poll(&mut std::task::Context::from_waker(waker));
        }
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    fn line(feed: u32) -> SourceLine {
        SourceLine {
            source: iptv_library::GuideSource {
                feed: FeedId(feed),
                provider_index: None,
                url: iptv_providers::SecretUrl::new("http://guide.example.test/e.xml"),
                name: None,
                enabled: true,
                shift_minutes: 0,
            },
            result: None,
        }
    }

    /// The Guide sources screen on a fake store with one source, a button
    /// that reads the stored sources again after the source went, and a
    /// button that writes what the presses did.
    #[component]
    fn ReloadFixture() -> impl IntoElement {
        let state = Rc::new(FakeEpgSourcesState::default());
        state.lines.borrow_mut().push(line(1));
        let inspected = Rc::clone(&state);
        let store = EpgSourcesStore::new(
            FakeEpgSourcesPort {
                state: Rc::clone(&state),
            },
            ReadyTasks,
            Quiet,
            Quiet,
            EpgSourcesHooks {
                open_inspect: Rc::new(move |playlist| {
                    inspected.inspected.borrow_mut().push(playlist)
                }),
                ..Default::default()
            },
        );
        store.open(SourceId(7));
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        let outcome = signal(String::new());
        let removing = Rc::clone(&state);
        let checked = Rc::clone(&state);
        view()
            .w(px(1280.))
            .h(px(720.))
            .child(text("Reload").on_press(move || {
                removing.lines.borrow_mut().clear();
                store.reload();
            }))
            .child(text("Check").on_press(move || {
                let updates = checked
                    .calls
                    .borrow()
                    .iter()
                    .filter(|call| call.starts_with("update_source"))
                    .count();
                let opened = checked.inspected.borrow().len();
                outcome.set(format!("updates {updates} inspected {opened}"));
            }))
            .child(text(move || outcome.get()))
            .child(layer(store, kit, TouchHook::new(|| {}), || false))
    }

    /// Presses the fixture's button `label` (under the full-screen layer,
    /// so by its node).
    fn press_button(app: &mut crate::test_support::headless::Headless, label: &str) {
        let button = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.text.as_ref().is_some_and(|t| t.text.text == label))
            .unwrap()
            .id;
        app.engine()
            .control()
            .dispatch_event(button, EventKind::Press, EventPayload::None);
        app.settle();
    }

    /// A48: the viewer sees "Update the guide now" and presses it, but the
    /// stored sources are read again first (the only source went), so every
    /// row moves up one place. The press on the node that showed "Update the
    /// guide now" runs the update and opens nothing else.
    #[test]
    fn a_press_on_a_row_that_moved_acts_on_what_it_showed() {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ReloadFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Update the guide now").unwrap();
        let nodes = app.screen().layout_nodes();
        let mut pressed = nodes
            .iter()
            .find(|n| {
                n.text
                    .as_ref()
                    .is_some_and(|t| t.text.text == "Update the guide now")
            })
            .unwrap()
            .id;
        while nodes
            .iter()
            .find(|n| n.id == pressed)
            .unwrap()
            .test_id
            .as_deref()
            != Some("guide-source-row")
        {
            pressed = nodes.iter().find(|n| n.id == pressed).unwrap().parent;
        }
        let rows = |screen: &nsh_testing::Screen| {
            screen
                .layout_nodes()
                .iter()
                .filter(|n| !n.hidden && n.test_id.as_deref() == Some("guide-source-row"))
                .count()
        };
        assert_eq!(
            rows(app.screen()),
            5,
            "the source, then Add, Update, Inspect, Clear"
        );
        press_button(&mut app, "Reload");
        // The source went: four rows, each one place up.
        app.wait_until("the list read again", nsh_testing::WAIT, |screen| {
            rows(screen) == 4
        })
        .unwrap();
        app.engine()
            .control()
            .dispatch_event(pressed, EventKind::Press, EventPayload::None);
        app.settle();
        press_button(&mut app, "Check");
        app.wait_for("text:/^updates /").unwrap();
        assert!(
            app.screen().shows("updates 1 inspected 0"),
            "no other row opened, and the pressed row ran: {:?}",
            app.screen().texts()
        );
    }
}
