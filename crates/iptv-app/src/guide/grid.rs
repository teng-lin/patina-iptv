//! The guide grid: a time ruler, one virtualized row per channel of the list
//! on screen (`lists.rs`) with its programs across the full remaining
//! width, and a now-line. Rows are numbered by their place in the list;
//! `at.index()` is a row, the catalog channel comes from the list.
//!
//! The look: programs are rounded cells on the window color; the focused
//! program is a light pill with dark text, the rest of its row lighter
//! cells with white titles, every other row dimmed (gray titles). Sizes are
//! dp at full size, the same on TV, tablet and a full-screen desktop; a
//! smaller desktop window scales them (`scale.rs`; `fonts.rs` has the type).
//!
//! The timeline pans by touch and mouse drags (`pan.rs`): the rows hold
//! the programs of a band a little wider than the window and slide them,
//! with the ruler's times and the now line, by one animated offset.

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::reorder_drag::{DragList, order_outline_kit};
use crate::stores::guide::{GuideCommand, GuideStore};

mod cell;
mod channel;
use cell::RowFocus;
pub(crate) mod keys;
#[cfg(feature = "mixed-screens")]
pub(crate) mod missing_favorites;
mod pan;
#[cfg(feature = "mixed-pilot")]
pub(crate) mod row_slot;
mod ruler;
mod wheel;

const BAND: i32 = 360 + 2 * iptv_presentation::guide::timeline::MARGIN;
use pan::Pan;

use iptv_core::guide::Schedule;
use iptv_presentation::guide::Pane;
use iptv_presentation::lists::ListView;
use iptv_presentation::lists::{FAVORITES, RECENT};
use nsh_core::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::kit::fonts::CHANNEL;
use crate::kit::guide_appearance::{NOW_W, NowLine};
use crate::kit::scale::Scale;
use crate::theme::{RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

/// Resolve the identity carried by a rendered row against the current list.
fn tapped_row(view: &ListView, key: Option<&str>) -> Option<usize> {
    key.and_then(|key| view.find_channel(key))
}

/// The channel column: its share of the window's width, within bounds
/// (scaled).
const CHANNEL_SHARE: f32 = 0.36;
const CHANNEL_MIN: f32 = 234.0;
const CHANNEL_MAX: f32 = 576.0;
/// Cells every row keeps: about 12 per window of programs, across the
/// band. A row with more (short) programs adds a cell for each.
const CELLS: usize = 17;
/// The same for a window wider than the usual band.
const WIDE_CELLS: usize = 40;
const WHITE: u32 = 0xFFFFFF;

/// The channel column's width now (reactive: the window's size).
pub fn channel_width() -> f32 {
    let scale = crate::kit::scale::now();
    (crate::kit::viewport::size().width.0 * CHANNEL_SHARE)
        .clamp(CHANNEL_MIN * scale, CHANNEL_MAX * scale)
}

#[cfg(any(test, not(feature = "mixed-screens")))]
pub(crate) fn guide(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    rows: ElementRef,
) -> impl IntoElement {
    guide_inner(
        store,
        kit,
        touch,
        rows,
        #[cfg(feature = "mixed-screens")]
        computed(|| false),
        #[cfg(feature = "mixed-screens")]
        computed(|| false),
        #[cfg(feature = "mixed-screens")]
        None,
        #[cfg(feature = "mixed-screens")]
        None,
    )
}

#[cfg(feature = "mixed-screens")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mixed_guide(
    tsx_ruler_label: Memo<bool>,
    tsx_empty_state: Memo<bool>,
    ruler_binding: Option<crate::guide::header::model::RulerBinding>,
    missing_banner: Option<missing_favorites::BannerHost>,
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    rows: ElementRef,
) -> impl IntoElement {
    guide_inner(
        store,
        kit,
        touch,
        rows,
        tsx_ruler_label,
        tsx_empty_state,
        ruler_binding,
        missing_banner,
    )
}

#[allow(clippy::too_many_arguments)]
fn guide_inner(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    rows: ElementRef,
    #[cfg(feature = "mixed-screens")] tsx_ruler_label: Memo<bool>,
    #[cfg(feature = "mixed-screens")] tsx_empty_state: Memo<bool>,
    #[cfg(feature = "mixed-screens")] ruler_binding: Option<
        crate::guide::header::model::RulerBinding,
    >,
    #[cfg(feature = "mixed-screens")] missing_banner_host: Option<missing_favorites::BannerHost>,
) -> impl IntoElement {
    // The program area's width: the window always spans all of it.
    let width = signal(0.0_f32);
    let size = Scale::new();
    let pan = Pan::new(store, touch, width);
    #[cfg(feature = "mixed-screens")]
    if let Some(binding) = ruler_binding {
        binding.attach(pan.band().base, pan.away(), Rc::new(move || pan.to_now()));
        effect(move || {
            binding.update(pan.band().base, pan.away());
        });
    }
    #[cfg(feature = "mixed-screens")]
    let lineup = ruler_binding.and_then(|binding| binding.lineup_slot());
    let drag = DragList::new(kit, touch, size, rows, (store.hooks().drag_callbacks)())
        .guide(channel_width);
    let now = computed(move || store.focus_now());
    let order_scope = computed(move || (store.hooks().guide_order_scope)());
    let order_keys = computed(move || {
        order_scope.with(|scope| {
            scope
                .as_ref()
                .map(|(scope, list)| (store.hooks().guide_order_keys)(scope, list))
        })
    });
    effect(move || {
        if let Some(keys) = order_keys.get() {
            untracked(|| (store.hooks().invalidate_changed_guide_order)(&keys));
        }
    });
    let order =
        computed(move || order_keys.with(|keys| (store.hooks().guide_order)(keys.as_ref()?)));
    let order_ready = computed(move || order.with(Option::is_some));
    let order_focus = computed(move || (store.hooks().guide_order_focus)());
    let count = computed(move || {
        order.with(|order| order.as_ref().map_or_else(|| store.list_len(), Vec::len))
    });
    let focused = computed(move || {
        if order_ready.get() {
            return None;
        }
        (store.hooks().guide_data)();
        let view = (store.hooks().list_view)();
        let f = store.focus();
        (f.pane == Pane::Guide).then(|| (f.channel, f.program(&view).start))
    });
    // Read where used: a memo of it went stale on window resizes.
    let column: fn() -> f32 = channel_width;
    // Rows are numbered by place: the list's length is its widest number.
    let number_w = computed(move || {
        if (store.hooks().show_channel_numbers)() {
            crate::guide::numbers::column_width(
                store.list_len(),
                size.of(CHANNEL) * (store.hooks().font_factor)(),
            )
        } else {
            0.0
        }
    });
    // Now in the band (the slide brings it on screen or past the edge).
    let now_x = computed(move || {
        let at = now.get() - pan.band().base;
        let rows = store.list_len() > 0;
        (rows && (0..=BAND).contains(&at)).then(|| at as f32 * pan.scale())
    });
    scroll_to_focus_on_new_list(store, rows, order_focus);
    let was_reordering = std::cell::Cell::new(false);
    effect(move || {
        let draft = order_focus.get();
        let was_reordering = was_reordering.replace(draft.is_some());
        if let Some((row, _)) = draft {
            if !untracked(|| drag.active()) {
                rows.scroll_to_index(row as u32, percentage(0.5), px(0.0), false);
            }
        } else if was_reordering {
            scroll_to_focused_row(store, rows);
        }
    });
    let list_body = pan::panning(view(), pan)
        .flex_1()
        .overflow_hidden()
        .child(
            drag.with_grips(
                view().flex_1().overflow_hidden().child(
                    list(
                        move || count.get(),
                        move |at| {
                            let channel = computed(move || {
                                order.with(|order| match order {
                                    Some(channels) => channels.get(at.index()).copied(),
                                    None => store.list_channel(at.index()),
                                })
                            });
                            let editing = computed(move || {
                                order_focus.get().and_then(|(row, selected)| {
                                    (row == at.index()).then_some(selected)
                                })
                            });
                            // A slot can recycle while its list stays the same. Keep
                            // its snapshot current without remounting on scroll, but
                            // give a changed identity its own snapshot so a queued
                            // press cannot observe the replacement before unmount.
                            let snapshot = Rc::new(RefCell::new((
                                Rc::new(RefCell::new((store.hooks().list_view)())),
                                0_u64,
                            )));
                            let previous = snapshot.clone();
                            each(
                                move || {
                                    // A list update can outlive the recycled row's owner.
                                    if channel.try_get().is_none() {
                                        return Vec::new();
                                    }
                                    // Keep the measured list alive for page keys and edge
                                    // scrolling. A full lease needs no native row subtree.
                                    #[cfg(feature = "mixed-screens")]
                                    if lineup.is_some_and(|slot| slot.full.get()) {
                                        return vec![None];
                                    }
                                    let _ = store.list_rc();
                                    (store.hooks().data_version)();
                                    let current = (store.hooks().list_view)();
                                    let index = untracked(|| at.index());
                                    let mut previous = previous.borrow_mut();
                                    if previous.0.borrow().channel_key(index)
                                        != current.channel_key(index)
                                    {
                                        previous.0 = Rc::new(RefCell::new(current));
                                        previous.1 += 1;
                                    } else {
                                        *previous.0.borrow_mut() = current;
                                    }
                                    vec![Some(previous.1)]
                                },
                                |generation| *generation,
                                move |generation, _| {
                                    if generation.get_untracked().is_none() {
                                        return view()
                                            .h(move || px(crate::kit::guide_appearance::channel_row_height(size)))
                                            .into_element();
                                    }
                                    let snapshot = snapshot.borrow().0.clone();
                                    let key =
                                        computed(move || snapshot.borrow().channel_key(at.index()));
                                    row(
                                        store,
                                        kit,
                                        touch,
                                        at,
                                        (column, pan, size),
                                        focused,
                                        number_w,
                                        (channel, editing, order_ready),
                                        key,
                                    )
                                    .into_element()
                                },
                            )
                        },
                    )
                    .estimated_item_size(move || {
                        px(crate::kit::guide_appearance::channel_row_height(size))
                    })
                    .element_ref(&rows)
                    .on_scroll(move |event: &ScrollEvent| drag.scrolled(*event))
                    // Scrolling the channels never tunes: a preview
                    // waiting to start stops (`browse_playback`).
                    .on_scroll_drag_start(move |_: &Point<Points>| (store.hooks().browse_dragged)())
                    .on_viewable_items_change(move |v: &ViewableItems| {
                        if !(store.hooks().guide_order_open)() {
                            store.command(GuideCommand::SetVisibleRows(v.viewable));
                        }
                    })
                    .flex_1(),
                ),
            ),
        )
        .child(when(
            move || (store.hooks().now_line)() == NowLine::Grid,
            // Now, over the programs only, sliding with them.
            move || {
                view()
                    .absolute()
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .left(move || px(column()))
                    .right(px(0.0))
                    .overflow_hidden()
                    .pointer_events(PointerEvents::None)
                    .child(
                        view()
                            .absolute()
                            .top(px(0.0))
                            .h_full()
                            .w(px(NOW_W))
                            .test_id("guide-now-line")
                            .opacity(move || if now_x.get().is_some() { 1.0_f32 } else { 0.0 })
                            .left(move || px(now_x.get().unwrap_or(0.0) - NOW_W / 2.0))
                            .bind_translate_x(&pan.offset())
                            .bg(move || rgb(kit.with_theme(|t| t.guide().now_line)))
                            .child(
                                view()
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(0.0))
                                    .w(px(NOW_W / 2.0))
                                    .h_full()
                                    .bg(rgb(crate::theme::FOCUSED_TEXT)),
                            ),
                    )
            },
        ))
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                when(move || tsx_empty_state.get(), view)
                    .otherwise(move || empty_state(store, kit, touch, size))
                    .into_element()
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                empty_state(store, kit, touch, size).into_element()
            }
        })
        .child(groups_cue(store, kit))
        .child(hint_card(store, kit));
    // Favorites missing from their playlists' latest updates: a line above
    // the channels, never a row (`missing_favorites`).
    #[cfg(all(patina_embedded_ui, not(test)))]
    let missing_banner_fallback = move || {
        // Keep a lost renderer's alert in the banner slot above the timeline.
        when(
            move || (store.hooks().missing_favorites_banner)().is_some(),
            move || {
                crate::kit::renderer_alert(move || {
                    missing_banner_host.is_some_and(|host| host.covered.get())
                })
                .py(move || size.px(6.0))
            },
        )
    };
    #[cfg(any(test, not(patina_embedded_ui)))]
    let missing_banner_fallback = move || {
        let missing = computed(move || (store.hooks().missing_favorites_banner)());
        let missing_text = move || {
            missing.with(|m| {
                m.as_deref()
                    .map(|keys| (store.hooks().missing_favorites_summary)(keys))
                    .unwrap_or_default()
            })
        };
        when(
            move || missing.with(Option::is_some),
            move || {
                view()
                    .test_id("missing-favorites-banner")
                    .flex_row()
                    .items_center()
                    .gap(move || size.px(12.0))
                    .px(move || size.px(16.0))
                    .py(move || size.px(6.0))
                    .child(crate::kit::ui_kit::caption(size, missing_text).flex_1())
                    // On a TV with a remote, the Favorites group menu has these.
                    .child(when(
                        move || kit.back_controls(),
                        move || {
                            view()
                                .flex_row()
                                .gap(move || size.px(12.0))
                                .child(
                                    crate::kit::ui_kit::button_kit(
                                        kit,
                                        touch,
                                        size,
                                        move || tr("Review"),
                                        || false,
                                        move || (store.hooks().missing_favorites_confirm_removal)(),
                                    )
                                    .test_id("missing-favorites-review"),
                                )
                                .child(
                                    crate::kit::ui_kit::button_kit(
                                        kit,
                                        touch,
                                        size,
                                        "×",
                                        || false,
                                        move || (store.hooks().missing_favorites_dismiss)(),
                                    )
                                    .label(move || tr("Dismiss"))
                                    .test_id("missing-favorites-dismiss"),
                                )
                        },
                    ))
            },
        )
    };
    #[cfg(feature = "mixed-screens")]
    let missing_banner = missing_favorites::banner_view(
        missing_banner_host,
        store,
        kit,
        touch,
        size,
        missing_banner_fallback,
    );
    #[cfg(not(feature = "mixed-screens"))]
    let missing_banner = missing_banner_fallback();
    let timeline = wheel::trackball(pan, list_body).flex_1();
    #[cfg(feature = "mixed-screens")]
    let timeline = match lineup {
        Some(slot) => under_lineup(slot, touch, timeline),
        None => timeline.into_element(),
    };
    view()
        .flex_1()
        .bg(move || (store.hooks().surface_bg)(kit.with_theme(|t| t.background.window)))
        .child(ruler::ruler(
            store,
            kit,
            size,
            column,
            pan,
            now_x,
            width,
            #[cfg(feature = "mixed-screens")]
            tsx_ruler_label,
            #[cfg(feature = "mixed-screens")]
            computed(move || lineup.is_some_and(|slot| slot.shown.get())),
        ))
        .child(missing_banner)
        .child(timeline)
}

/// The native rows with the lineup over them. They stay mounted and laid out
/// while it shows: keys scroll by the rows they report. The lineup has no
/// presses of its own, so one on it goes back to the native rows, as moving a
/// mouse does.
#[cfg(feature = "mixed-screens")]
fn under_lineup(
    slot: crate::guide::header::model::LineupSlot,
    touch: TouchHook,
    timeline: impl IntoElement + 'static,
) -> AnyElement {
    let shown = slot.shown;
    view()
        .flex_1()
        .child(
            view()
                .flex_1()
                .opacity(move || if shown.get() { 0.0_f32 } else { 1.0 })
                .accessibility_elements_hidden(move || shown.get())
                .pointer_events(move || {
                    if shown.get() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .child(timeline),
        )
        .child(when(
            move || shown.get(),
            move || {
                view()
                    .test_id("guide-lineup-layer")
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .on_press(move || touch.notify())
                    .child(slot.view())
            },
        ))
        .into_element()
}

/// Over an empty list: what it would hold and how to fill it.
fn empty_state(store: GuideStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let empty = move || store.list_len() == 0 && store.facts().game_guide.is_none();
    let settings = computed(move || (store.hooks().empty_group_settings_available)());
    let remove_missing = computed(move || (store.hooks().missing_favorites_empty)());
    let message = move || {
        match store.list_entry() {
        FAVORITES if remove_missing.get() => (store.hooks().missing_favorites_empty_text)(),
        FAVORITES => tr(
            "No favorite channels yet. Hold OK (or press Menu) on a channel and choose “Add to favorites”, or star channels with “Manage favorites…”.",
        )
        .to_owned(),
        RECENT => tr("Channels you watch will appear here.").to_owned(),
        _ => tr("This group has no channels.").to_owned(),
    }
    };
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .px(px(40.0))
        .gap(px(12.0))
        .accessibility_elements_hidden(move || !empty())
        .opacity(move || if empty() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if settings.get() || remove_missing.get() {
                PointerEvents::BoxNone
            } else {
                PointerEvents::None
            }
        })
        .child(
            text(message)
                .text_size(px(16.0))
                .text_center()
                .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA)),
        )
        .child(when(
            move || remove_missing.get(),
            move || {
                crate::kit::ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Remove missing favorites…"),
                    move || store.focus_pane() == Pane::Guide,
                    move || (store.hooks().missing_favorites_confirm_removal)(),
                )
                .test_id("missing-favorites-remove")
            },
        ))
        .child(when(
            move || settings.get() && !remove_missing.get(),
            move || {
                crate::kit::ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Group settings"),
                    move || store.focus_pane() == Pane::Guide,
                    move || {
                        (store.hooks().open_empty_group_settings)();
                    },
                )
            },
        ))
}

/// Keep discovery local to this grid. Setting Focus::hint would consume Back.
fn groups_cue(store: GuideStore, kit: Kit) -> impl IntoElement {
    let seen = signal(false);
    effect(move || {
        if !seen.get() && store.focus_pane() == Pane::Groups {
            seen.set(true);
        }
    });
    when(
        move || {
            if seen.get() || !kit.keys_shown() {
                return false;
            }
            let focus = store.focus();
            let hooks = store.hooks();
            focus.pane == Pane::Guide
                && !focus.hint
                && store.list_len() > 0
                && store.facts().game_guide.is_none()
                && !(hooks.inline_order_open)()
                && !(hooks.guide_order_open)()
                && (hooks.groups_hold_available)()
                && {
                    // Left can land at the live listing's start. Match Back's
                    // return_to_now check even when that minute isn't now.
                    (hooks.guide_data)();
                    focus.program(&(hooks.list_view)()).airing(focus.now)
                        == iptv_core::guide::Airing::Live
                }
        },
        move || {
            view()
                .test_id("guide-groups-cue")
                .absolute()
                .right(px(16.0))
                .bottom(px(16.0))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(RADIUS))
                .bg(move || tint(kit.with_theme(|t| t.background.alt), 0xF0))
                .pointer_events(PointerEvents::None)
                .child(
                    text(move || format!("{} ◀  ·  {}", tr("Hold"), tr("Groups")))
                        .text_size(move || crate::kit::scale::tv_hint_size(px(14.0)))
                        .text_color(rgb(WHITE)),
                )
        },
    )
}

/// After a group was chosen: what the keys do here, until a key or Back.
fn hint_card(store: GuideStore, kit: Kit) -> impl IntoElement {
    let shown = move || store.focus().hint && kit.keys_shown();
    let groups_hold = computed(move || {
        matches!(crate::kit::input::PROFILE, iptv_nav::Profile::Remote)
            && shown()
            && (store.hooks().groups_hold_available)()
    });
    view()
        .absolute()
        .right(px(16.0))
        .bottom(px(16.0))
        .px(px(16.0))
        .py(px(12.0))
        .gap(px(4.0))
        .rounded(px(RADIUS))
        .bg(move || tint(kit.with_theme(|t| t.background.alt), 0xF0))
        .accessibility_elements_hidden(move || !shown())
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
        .pointer_events(PointerEvents::None)
        .children((0..4).map(|i| {
            text(move || hint_lines(groups_hold.get())[i])
                .text_size(px(13.0))
                .text_color(rgb(WHITE))
        }))
}

/// What the keys do in the guide: a remote's, or a desktop keyboard's
/// (`iptv_nav::Profile`).
fn hint_lines(groups_hold: bool) -> [&'static str; 4] {
    match crate::kit::input::PROFILE {
        iptv_nav::Profile::Remote => [
            tr("◀  ·  earlier programs, then groups"),
            if groups_hold {
                tr("Hold ◀  ·  groups      Search  ·  search")
            } else {
                tr("◀ in the groups  ·  search")
            },
            tr("Hold OK  ·  menu"),
            tr("Back to close"),
        ],
        iptv_nav::Profile::Keyboard if crate::host::MACOS => [
            tr("◀  ·  earlier programs, then groups"),
            tr("Tab  ·  groups      / or ⌘F  ·  search"),
            tr("Home  ·  now      Shift ◀ ▶  ·  hours      ⌘ ◀ ▶  ·  days"),
            tr("◀ in the groups  ·  search      m  ·  menu"),
        ],
        iptv_nav::Profile::Keyboard => [
            tr("◀  ·  earlier programs, then groups"),
            tr("Tab  ·  groups      / or Ctrl+F  ·  search"),
            tr("Home  ·  now      Shift ◀ ▶  ·  hours      Ctrl ◀ ▶  ·  days"),
            tr("◀ in the groups  ·  search      m  ·  menu"),
        ],
    }
}

/// A new schedule or a new list shows the focused row (the focus is kept
/// by identity, but the list keeps its scroll offset across a count
/// change). A day of listings paged in (a timeline pan reaching it) keeps
/// the rows where a finger scrolled them (#88).
fn scroll_to_focus_on_new_list(
    store: GuideStore,
    list: ElementRef,
    order_focus: Memo<Option<(usize, bool)>>,
) {
    effect(move || {
        (store.hooks().data_version)();
        store.scroll_list_revision();
        if order_focus.get_untracked().is_none() {
            scroll_to_focused_row(store, list);
        }
    });
}

fn scroll_to_focused_row(store: GuideStore, list: ElementRef) {
    let row = store.focus_untracked().channel;
    list.scroll_to_index(
        row.saturating_sub(2) as u32,
        percentage(0.0),
        px(0.0),
        false,
    );
}

/// The column's width, the panned timeline and the size scale.
type Geometry = (fn() -> f32, Pan, Scale);

/// An iPad's tap on the guide beside the open groups column (and rail)
/// closes them, as a tap beside a side panel does there, and does nothing
/// else (it plays nothing). Whether they were open. Elsewhere a tap or
/// click keeps acting at once. Its callers settle a groups column step
/// first (`lists::settle`): the tap chooses the group the focus is on,
/// whether it comes before or after the step's wait.
pub(crate) fn closed_columns(store: GuideStore) -> bool {
    if !crate::IOS || store.focus_untracked().pane == Pane::Guide {
        return false;
    }
    store.command(GuideCommand::CloseColumns { clear_hint: false });
    true
}

#[allow(clippy::too_many_arguments)]
fn row(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    at: Position,
    (column, pan, size): Geometry,
    focused: Memo<Option<(usize, i32)>>,
    number_w: Memo<f32>,
    (channel, editing, order_ready): (Memo<Option<usize>>, Memo<Option<bool>>, Memo<bool>),
    key: Memo<Option<String>>,
) -> impl IntoElement {
    let programs = computed(move || {
        (store.hooks().guide_data)();
        let base = pan.band().base;
        channel.get().map_or_else(Vec::new, |ch| {
            (store.hooks().catalog)().programs_between(ch, base, pan.minutes())
        })
    });
    // The focus can reach every program, so each has a cell to show it.
    let cell_count = computed(move || {
        let kept = if pan.minutes() > iptv_presentation::guide::timeline::BAND {
            WIDE_CELLS
        } else {
            CELLS
        };
        programs.with(Vec::len).max(kept)
    });
    // The focused program's start when this row has the focus (a memo
    // per row: a key moving the focus re-runs the cells of the two rows
    // it leaves and enters only, not every row's).
    let focus = computed(move || {
        focused
            .get()
            .and_then(|(row, start)| (row == at.index()).then_some(start))
    });
    // The row with the focus: lighter cells, white titles.
    let lit = computed(move || focus.get().is_some());
    // Now, for the past cells the row cannot replay (a memo: keys move
    // the focus without the cells' dimming running again).
    let now = computed(move || store.focus_now());
    let selected = computed(move || {
        if (store.hooks().guide_order_open)() {
            return None;
        }
        let f = store.focus();
        (f.channel == at.index()).then(|| {
            (store.hooks().guide_data)();
            let view = (store.hooks().list_view)();
            f.program(&view).start
        })
    });
    let focus = RowFocus {
        start: focus,
        lit,
        selected,
    };
    let cell_key = key;
    #[cfg(feature = "mixed-pilot")]
    let slot = row_slot::RowSlot::current();
    let cell = move |i| {
        cell::cell(
            store,
            (kit, touch),
            (at, i),
            (programs, channel, cell_key),
            focus,
            now,
            (pan, size),
            #[cfg(feature = "mixed-pilot")]
            slot,
        )
    };
    let cells = view()
        .absolute()
        .inset_0()
        .bind_translate_x(&pan.offset())
        .children((0..CELLS).map(cell))
        .child(each(
            move || (CELLS..cell_count.get()).collect::<Vec<_>>(),
            |i| *i,
            move |i, _| cell(i.get_untracked()),
        ));
    #[cfg(feature = "mixed-pilot")]
    let cells = match slot {
        Some(slot) => cells.child(slot.view(at, move || cell::slot_metrics(size))),
        None => cells,
    };
    view()
        .test_id("guide-row")
        .h(move || px(crate::kit::guide_appearance::channel_row_height(size)))
        .flex_row()
        .child(channel::cell(
            store,
            (kit, touch),
            at,
            (channel, cell_key),
            (column, pan, size),
            number_w,
            (editing, order_ready),
        ))
        .child(
            view()
                .flex_1()
                .overflow_hidden()
                .accessibility_elements_hidden(move || (store.hooks().guide_order_open)())
                .pointer_events(move || {
                    if (store.hooks().guide_order_open)() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .child(cells),
        )
        .child(order_outline_kit(kit, move || editing.get() == Some(true)))
}

#[cfg(test)]
mod tap_tests {
    use super::*;
    use iptv_core::guide::SyntheticSchedule;
    use iptv_presentation::lists::ChannelList;
    use std::rc::Rc;

    #[test]
    fn a_rendered_channel_resolves_after_reorder_and_disappears_when_removed() {
        let catalog = Rc::new(SyntheticSchedule);
        let old = ListView::new(catalog.clone(), Rc::new(ChannelList::new(0, vec![0])));
        let key = old.channel_key(0).unwrap();
        let reordered = ListView::new(catalog.clone(), Rc::new(ChannelList::new(0, vec![1, 2, 0])));
        assert_eq!(tapped_row(&reordered, Some(&key)), Some(2));
        let removed = ListView::new(catalog, Rc::new(ChannelList::new(0, vec![1, 2])));
        assert_eq!(tapped_row(&removed, Some(&key)), None);
    }

    /// A rendered key is resolved again against the list at the instant
    /// of the tap. A successful earlier lookup cannot authorize a new row.
    #[test]
    fn target_traces_match_shared_contract() {
        const TRACES: &str = include_str!("../../../../contracts/stability/target-traces.tsv");
        let list = |channels| {
            ListView::new(
                Rc::new(SyntheticSchedule),
                Rc::new(ChannelList::new(0, channels)),
            )
        };
        let intended = list(vec![0]).channel_key(0).unwrap();
        let replacement = list(vec![1]).channel_key(0).unwrap();
        assert_ne!(intended, replacement);

        assert_eq!(TRACES.lines().count(), 5);
        for line in TRACES.lines() {
            let (trace, expected) = line.split_once('\t').unwrap();
            let mut view = list(vec![]);
            let mut saw_ready = false;
            for event in trace.chars() {
                match event {
                    '-' => (),
                    'P' => view = list(vec![0]),
                    'C' => saw_ready = tapped_row(&view, Some(&intended)).is_some(),
                    'R' => view = list(vec![1]),
                    _ => panic!("unknown target event {event}"),
                }
            }
            let visible = match view.channel_key(0) {
                None => 0,
                Some(key) if key == intended => 1,
                Some(key) if key == replacement => 2,
                other => panic!("unexpected target {other:?}"),
            };
            let allowed = tapped_row(&view, Some(&intended)).is_some();
            let actual = format!("{visible}\t{}\t{}", u8::from(saw_ready), u8::from(allowed));
            assert_eq!(actual, expected, "target after {trace}");
        }
    }

    struct VersionedSchedule {
        version: u64,
        revised: bool,
    }

    impl Schedule for VersionedSchedule {
        fn channel_count(&self) -> usize {
            SyntheticSchedule.channel_count()
        }
        fn group_count(&self) -> usize {
            SyntheticSchedule.group_count()
        }
        fn group_start(&self, group: usize) -> usize {
            SyntheticSchedule.group_start(group)
        }
        fn program_at(&self, channel: usize, minute: i32) -> iptv_core::guide::Program {
            SyntheticSchedule.program_at(channel, minute)
        }
        fn programs_between(
            &self,
            channel: usize,
            from: i32,
            minutes: i32,
        ) -> Vec<iptv_core::guide::Program> {
            SyntheticSchedule.programs_between(channel, from, minutes)
        }
        fn catchup_days(&self, channel: usize) -> u8 {
            SyntheticSchedule.catchup_days(channel)
        }
        fn channel_name(&self, channel: usize) -> String {
            format!("Version {} Channel {}", self.version, channel + 1)
        }
        fn group_label(&self, group: usize) -> iptv_core::guide::GroupName {
            SyntheticSchedule.group_label(group)
        }
        fn listing(
            &self,
            channel: usize,
            program: iptv_core::guide::Program,
        ) -> Option<iptv_core::guide::Listing> {
            if program == self.program_at(channel, 0) {
                let title = if self.revised {
                    "New listing"
                } else {
                    "Original listing"
                };
                return Some(iptv_core::guide::Listing::Title(title.to_owned()));
            }
            SyntheticSchedule.listing(channel, program)
        }
        fn channel_key(&self, channel: usize) -> Option<String> {
            Some(format!("synthetic:{}:{channel}", self.version))
        }
        fn find_channel(&self, key: &str) -> Option<usize> {
            key.strip_prefix(&format!("synthetic:{}:", self.version))?
                .parse()
                .ok()
        }
    }

    /// Five-minute programs, back to back.
    struct ShortPrograms;

    impl Schedule for ShortPrograms {
        fn channel_count(&self) -> usize {
            SyntheticSchedule.channel_count()
        }
        fn group_count(&self) -> usize {
            SyntheticSchedule.group_count()
        }
        fn group_start(&self, group: usize) -> usize {
            SyntheticSchedule.group_start(group)
        }
        fn program_at(&self, _channel: usize, minute: i32) -> iptv_core::guide::Program {
            let start = minute.div_euclid(5) * 5;
            iptv_core::guide::Program {
                start,
                end: start + 5,
            }
        }
        fn programs_between(
            &self,
            channel: usize,
            from: i32,
            minutes: i32,
        ) -> Vec<iptv_core::guide::Program> {
            (from.div_euclid(5) * 5..from + minutes)
                .step_by(5)
                .map(|minute| self.program_at(channel, minute))
                .collect()
        }
        fn catchup_days(&self, _channel: usize) -> u8 {
            0
        }
        fn channel_name(&self, channel: usize) -> String {
            SyntheticSchedule.channel_name(channel)
        }
        fn group_label(&self, group: usize) -> iptv_core::guide::GroupName {
            SyntheticSchedule.group_label(group)
        }
        fn listing(
            &self,
            _channel: usize,
            program: iptv_core::guide::Program,
        ) -> Option<iptv_core::guide::Listing> {
            Some(iptv_core::guide::Listing::Title(format!(
                "Bulletin {}",
                program.start
            )))
        }
    }

    #[component]
    fn ShortProgramsGrid() -> impl IntoElement {
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use crate::stores::guide::{FocusStep, GuideHooks};
        use iptv_presentation::browse::{Columns, RailItem};
        use iptv_presentation::guide::Move;
        use iptv_presentation::lists::{ALL, VisibleEntries};

        let list = Rc::new(ChannelList::new(ALL, vec![0]));
        let store = GuideStore::new(
            list.clone(),
            GuideHooks {
                catalog: Rc::new(|| Rc::new(ShortPrograms)),
                list_view: Rc::new(move || ListView::new(Rc::new(ShortPrograms), list.clone())),
                ..Default::default()
            },
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        view()
            .w(px(960.0))
            .h(px(540.0))
            .child(text("Right").on_press(move || {
                let cols = Columns {
                    entries: VisibleEntries::all(ALL + 1),
                    rail: &[RailItem::Tv],
                    menu: iptv_presentation::browse::SectionMenu::Patina,
                    back_to_now: true,
                };
                let list = (store.hooks().list_view)();
                store.step_focus(&cols, &list, FocusStep::Navigate(Move::Right));
            }))
            .child(guide(store, kit, TouchHook::new(|| {}), element_ref()))
    }

    fn short_programs() -> crate::test_support::headless::Headless {
        let mut config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ShortProgramsGrid>());
        config.viewport = nsh_core::Size::new(px(960.0), px(540.0));
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("role:cell[Bulletin 0]").unwrap();
        app
    }

    #[test]
    fn right_through_short_programs_always_focuses_a_drawn_cell() {
        let mut app = short_programs();
        for step in 1..=40 {
            app.press("text:Right").unwrap();
            let cell = format!("role:cell[Bulletin {}]", step * 5);
            app.wait_for(&cell).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                app.screen().accessibility_state(&cell).unwrap().selected,
                "{cell} has the focus"
            );
        }
    }

    #[test]
    fn a_short_program_stays_within_its_own_time() {
        let app = short_programs();
        let nodes = app.screen().layout_nodes();
        let cells = nodes
            .iter()
            .filter(|n| n.test_id.as_deref() == Some("guide-program") && !n.hidden);
        let row = cells.clone().next().expect("a drawn program").parent;
        // Only distances within the row count: the list may not have placed it.
        let mut cells: Vec<_> = cells
            .filter(|n| n.parent == row)
            .map(|n| (n.bounds.origin.x.0, n.bounds.size.width.0))
            .collect();
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Programs before the window share its edge, without a width.
        cells.dedup_by_key(|cell| cell.0);
        assert!(cells.len() > 10, "{cells:?}");
        for pair in cells.windows(2) {
            assert!(
                pair[0].0 + pair[0].1 <= pair[1].0,
                "a program covers the next one: {pair:?}"
            );
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct NarrowGridProps {
        now: i32,
        channel: usize,
    }

    #[component]
    fn NarrowGrid(props: NarrowGridProps) -> impl IntoElement {
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use crate::stores::guide::GuideHooks;
        use iptv_presentation::guide::Focus;
        use iptv_presentation::lists::{ALL, Opening};

        let list = Rc::new(ChannelList::new(ALL, vec![props.channel]));
        let rows = list.clone();
        let store = GuideStore::new(
            list.clone(),
            GuideHooks {
                catalog: Rc::new(|| Rc::new(SyntheticSchedule)),
                list_view: Rc::new(move || ListView::new(Rc::new(SyntheticSchedule), rows.clone())),
                ..Default::default()
            },
        );
        store.command(GuideCommand::RestoreCatalog {
            list,
            focus: Focus {
                pane: Pane::Groups,
                visible: 150,
                ..Focus::at(props.now)
            },
            default_row: false,
            opening: Opening::Settled,
        });
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        view()
            .w(move || px(channel_width() + 240.0))
            .h(px(360.0))
            .child(guide(store, kit, TouchHook::new(|| {}), element_ref()))
    }

    #[test]
    fn narrow_columns_show_the_current_title_across_half_hour_boundaries() {
        use iptv_core::guide::Listing;

        for now in [0, 1, 28, 29, 30, 31, 58, 59] {
            // Match the sports fixture's live listing without starting the app.
            let channel = (0..SyntheticSchedule.channel_count())
                .find(|&ch| {
                    let p = SyntheticSchedule.program_at(ch, now);
                    p.start == now - 30 && p.end == now + 60
                })
                .expect("synthetic 90-minute listing");
            let program = SyntheticSchedule.program_at(channel, now);
            let Some(Listing::Title(title)) = SyntheticSchedule.listing(channel, program) else {
                panic!("missing synthetic title at :{now:02}");
            };
            let root = nsh_core::element::Root::new::<NarrowGrid>(move || NarrowGridProps {
                now,
                channel,
            });
            let mut config = nsh_engine::EngineConfig::new(root);
            config.viewport = nsh_core::Size::new(px(1600.0), px(1000.0));
            let mut app =
                crate::test_support::headless::Headless::start_controlled(config).unwrap();
            app.wait_for(&format!("id:guide-row >> text:{title}"))
                .unwrap_or_else(|err| panic!(":{now:02} {err}"));
        }
    }

    #[component]
    fn GroupsCueFixture() -> impl IntoElement {
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use crate::stores::guide::{FocusStep, GuideHooks};
        use iptv_presentation::browse::{Columns, RailItem};
        use iptv_presentation::guide::Move;
        use iptv_presentation::lists::{ALL, VisibleEntries};

        let available = signal(true);
        let list = Rc::new(ChannelList::new(ALL, vec![0, 1]));
        let store = GuideStore::new(
            list.clone(),
            GuideHooks {
                list_view: Rc::new(move || ListView::new(Rc::new(SyntheticSchedule), list.clone())),
                groups_hold_available: Rc::new(move || available.get()),
                ..Default::default()
            },
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let step = move |action| {
            let cols = Columns {
                entries: VisibleEntries::all(ALL + 1),
                rail: &[RailItem::Tv],
                back_to_now: true,
                menu: iptv_presentation::browse::SectionMenu::Patina,
            };
            let list = (store.hooks().list_view)();
            store.step_focus(&cols, &list, action);
        };
        view()
            .w(px(960.0))
            .h(px(540.0))
            .child(text("Remap").on_press(move || available.set(false)))
            .child(text("Reset").on_press(move || available.set(true)))
            .child(text("Down").on_press(move || step(FocusStep::Navigate(Move::Down))))
            .child(text("Right").on_press(move || step(FocusStep::Navigate(Move::Right))))
            .child(text("Left").on_press(move || step(FocusStep::Navigate(Move::Left))))
            .child(text("Choose").on_press(move || step(FocusStep::Ok)))
            .child(text("Back").on_press(move || step(FocusStep::Back)))
            .child(text("Return").on_press(move || {
                store.command(GuideCommand::CloseColumns { clear_hint: false });
            }))
            .child(text(move || {
                let focus = store.focus();
                format!(
                    "{:?} row={} now={} hint={}",
                    focus.pane,
                    focus.channel,
                    focus.cursor == focus.now,
                    focus.hint
                )
            }))
            .child(guide(store, kit, TouchHook::new(|| {}), element_ref()))
    }

    #[test]
    fn groups_cue_precedes_first_use_without_arming_back_dismissal() {
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<GroupsCueFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let cue = "id:guide-groups-cue";
        let second_live = "text:Guide row=1 now=true hint=false";
        app.wait_for(cue).unwrap();
        app.wait_for("text:Guide row=0 now=true hint=false")
            .unwrap();
        app.press("text:Remap").unwrap();
        app.wait_for_gone(cue, std::time::Duration::from_secs(2))
            .unwrap();
        app.press("text:Reset").unwrap();
        app.wait_for(cue).unwrap();
        app.press("text:Down").unwrap();
        app.wait_for(second_live).unwrap();
        app.press("text:Right").unwrap();
        app.wait_for("text:Guide row=1 now=false hint=false")
            .unwrap();
        app.wait_for_gone(cue, std::time::Duration::from_secs(2))
            .unwrap();
        app.press("text:Back").unwrap();
        app.wait_for(second_live).unwrap();
        app.wait_for(cue).unwrap();
        app.press("text:Back").unwrap();
        app.wait_for("text:Groups row=1 now=true hint=false")
            .unwrap();
        app.press("text:Return").unwrap();
        app.wait_for(second_live).unwrap();
        app.wait_for_gone(cue, std::time::Duration::from_secs(2))
            .unwrap();
    }

    #[test]
    fn left_back_to_the_live_listing_restores_the_cue_and_back_opens_groups() {
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<GroupsCueFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let cue = "id:guide-groups-cue";
        app.wait_for(cue).unwrap();
        app.press("text:Down").unwrap();
        app.wait_for("text:Guide row=1 now=true hint=false")
            .unwrap();
        app.press("text:Right").unwrap();
        app.wait_for("text:Guide row=1 now=false hint=false")
            .unwrap();
        app.wait_for_gone(cue, std::time::Duration::from_secs(2))
            .unwrap();
        // Stepping left returns to the current minute within the live programme.
        app.press("text:Left").unwrap();
        app.wait_for(cue).unwrap();
        app.wait_for("text:Guide row=1 now=true hint=false")
            .unwrap();
        app.press("text:Back").unwrap();
        app.wait_for("text:Groups row=1 now=true hint=false")
            .unwrap();
    }

    #[test]
    fn only_the_post_selection_card_takes_a_back_press() {
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<GroupsCueFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let cue = "id:guide-groups-cue";
        let groups = "text:Groups row=0 now=true hint=false";
        app.wait_for(cue).unwrap();
        app.press("text:Back").unwrap();
        app.wait_for(groups).unwrap();
        app.wait_for_gone(cue, std::time::Duration::from_secs(2))
            .unwrap();
        app.press("text:Choose").unwrap();
        app.wait_for("text:Guide row=0 now=true hint=true").unwrap();
        app.press("text:Back").unwrap();
        app.wait_for("text:Guide row=0 now=true hint=false")
            .unwrap();
        app.press("text:Back").unwrap();
        app.wait_for(groups).unwrap();
    }

    #[component]
    fn StaleRowFixture() -> impl IntoElement {
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use crate::stores::guide::GuideHooks;
        let list = signal(Rc::new(ChannelList::new(0, vec![0])));
        let watched = signal(None::<usize>);
        let holder = stored(None::<GuideStore>);
        let store = GuideStore::new(
            list.get_untracked(),
            GuideHooks {
                catalog: Rc::new(|| Rc::new(SyntheticSchedule)),
                list_view: Rc::new(move || ListView::new(Rc::new(SyntheticSchedule), list.get())),
                watch_focused: Rc::new(move || {
                    let row = holder.with(|s| s.unwrap().focus_untracked().channel);
                    watched.set(list.get_untracked().channel(row));
                }),
                ..Default::default()
            },
        );
        holder.with(|s| *s = Some(store));
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        view()
            .w(px(1280.))
            .h(px(720.))
            .child(text("Publish").on_press(move || {
                watched.set(None);
                let next = Rc::new(ChannelList::new(0, vec![1, 2, 0]));
                list.set(next.clone());
                store.command(GuideCommand::ReplaceList {
                    game_guide: None,
                    list: next.clone(),
                    entry: 0,
                    owed: false,
                    keep_scroll: false,
                    keep_columns: false,
                    row: Some(2),
                    view: ListView::new(Rc::new(SyntheticSchedule), next),
                });
            }))
            .child(text("Replace").on_press(move || {
                watched.set(None);
                let next = Rc::new(ChannelList::new(0, vec![3, 2]));
                list.set(next.clone());
                store.command(GuideCommand::ReplaceList {
                    game_guide: None,
                    list: next.clone(),
                    entry: 0,
                    owed: false,
                    keep_scroll: false,
                    keep_columns: false,
                    row: None,
                    view: ListView::new(Rc::new(SyntheticSchedule), next),
                });
            }))
            .child(text("Remove").on_press(move || {
                watched.set(None);
                let next = Rc::new(ChannelList::new(0, vec![1, 2]));
                list.set(next.clone());
                store.command(GuideCommand::ReplaceList {
                    game_guide: None,
                    list: next.clone(),
                    entry: 0,
                    owed: false,
                    keep_scroll: false,
                    keep_columns: false,
                    row: None,
                    view: ListView::new(Rc::new(SyntheticSchedule), next),
                });
            }))
            .child(text(move || match watched.get() {
                Some(ch) => format!("Watched {ch}"),
                None => "Not watched".to_owned(),
            }))
            .child(guide(store, kit, TouchHook::new(|| {}), element_ref()))
    }

    #[component]
    fn CatalogRowFixture() -> impl IntoElement {
        use crate::kit::facts::{InputFacts, ThemeFacts};
        use crate::stores::guide::GuideHooks;
        let list = signal(Rc::new(ChannelList::new(0, vec![0])));
        let watched = signal(None::<usize>);
        let version = signal(0_u64);
        let revised = signal(false);
        let opened = signal(0);
        let catalog = move || {
            Rc::new(VersionedSchedule {
                version: version.get(),
                revised: revised.get(),
            })
        };
        let holder = stored(None::<GuideStore>);
        let store = GuideStore::new(
            list.get_untracked(),
            GuideHooks {
                catalog: Rc::new(move || catalog()),
                list_view: Rc::new(move || ListView::new(catalog(), list.get())),
                data_version: Rc::new(move || version.get()),
                guide_data: Rc::new(move || version.get() * 2 + u64::from(revised.get())),
                open_timeline_context: Rc::new(move || opened.update(|count| *count += 1)),
                watch_focused: Rc::new(move || {
                    let row = holder.with(|s| s.unwrap().focus_untracked().channel);
                    watched.set(list.get_untracked().channel(row));
                }),
                ..Default::default()
            },
        );
        holder.with(|s| *s = Some(store));
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        view()
            .w(px(1280.))
            .h(px(720.))
            .child(text("Revise").on_press(move || revised.set(true)))
            .child(text("Return to live").on_press(move || store.command(GuideCommand::JumpToNow)))
            .child(text("Scroll").on_press(move || {
                store.command(GuideCommand::JumpToNow);
                store.command(GuideCommand::StepTime {
                    minutes: 480,
                    view: (store.hooks().list_view)(),
                });
            }))
            .child(text(move || format!("Menus {}", opened.get())))
            .child(text("Publish catalog").on_press(move || {
                watched.set(None);
                version.set(1);
            }))
            .child(text(move || match watched.get() {
                Some(ch) => format!("Watched {ch}"),
                None => "Not watched".to_owned(),
            }))
            .child(guide(store, kit, TouchHook::new(|| {}), element_ref()))
    }

    #[test]
    fn a_press_on_a_replaced_row_never_selects_its_successor() {
        use nsh_core::{EventKind, EventPayload};
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<StaleRowFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("label:Channel 1").unwrap();
        let old = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some("guide-channel"))
            .unwrap()
            .id;
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Press, EventPayload::None);
        app.wait_for("text:Watched 0").unwrap();
        app.press("text:Publish").unwrap();
        app.wait_for("label:Channel 2").unwrap();
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Press, EventPayload::None);
        app.settle();
        assert!(app.screen().shows("Not watched") || app.screen().shows("Watched 0"));
        app.press("label:Channel 2").unwrap();
        app.wait_for("text:Watched 1").unwrap();
        app.press("text:Remove").unwrap();
        app.wait_for("text:Not watched").unwrap();
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Press, EventPayload::None);
        app.settle();
        assert!(app.screen().shows("Not watched"));
        let nodes = app.screen().layout_nodes();
        let mut id = nodes
            .iter()
            .find(|n| n.text.as_ref().is_some_and(|t| t.text.text == "Channel 2"))
            .unwrap()
            .id;
        loop {
            let node = nodes.iter().find(|n| n.id == id).unwrap();
            if node.test_id.as_deref() == Some("guide-channel") {
                break;
            }
            id = node.parent;
        }
        app.press("text:Replace").unwrap();
        app.wait_for("label:Channel 4").unwrap();
        app.engine()
            .control()
            .dispatch_event(id, EventKind::Press, EventPayload::None);
        app.settle();
        assert!(app.screen().shows("Not watched"));
        app.press("label:Channel 4").unwrap();
        app.wait_for("text:Watched 3").unwrap();
    }

    #[test]
    fn a_second_finger_cannot_redirect_a_hold_after_a_listing_change() {
        check_second_finger(false);
        check_second_finger(true);
    }

    fn check_second_finger(lift_before_press_down: bool) {
        use nsh_core::{EventKind, EventPayload, TouchEvent, TouchPhase, TouchPoint};
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<CatalogRowFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let live = "role:cell[Original listing]";
        app.wait_for(live).unwrap();
        let cell = app.screen().id(live).unwrap();
        let touch = |phase, count| {
            EventPayload::Touch(Box::new(TouchEvent {
                phase,
                timestamp: 0.0,
                points: (1..=count)
                    .map(|id| TouchPoint {
                        id,
                        target: cell,
                        path: vec![cell],
                        page: Default::default(),
                        location: Default::default(),
                        changed: id == count,
                        pointer_type: nsh_core::PointerType::Touch,
                        pressure: TouchPoint::default_pressure(phase, id == count),
                        tilt_x: 0.0,
                        tilt_y: 0.0,
                        barrel: false,
                        eraser: false,
                        coalesced: Vec::new(),
                    })
                    .collect(),
                modifiers: Default::default(),
                activated: None,
            }))
        };
        app.engine()
            .control()
            .dispatch_event(cell, EventKind::Touch, touch(TouchPhase::Start, 1));
        app.press("text:Revise").unwrap();
        app.wait_for("role:cell[New listing]").unwrap();
        assert_eq!(app.screen().id("role:cell[New listing]").unwrap(), cell);
        app.engine()
            .control()
            .dispatch_event(cell, EventKind::Touch, touch(TouchPhase::Start, 2));
        if lift_before_press_down {
            app.engine().control().dispatch_event(
                cell,
                EventKind::Touch,
                touch(TouchPhase::End, 2),
            );
        }
        for kind in [EventKind::PressDown, EventKind::LongPress] {
            app.engine()
                .control()
                .dispatch_event(cell, kind, EventPayload::None);
        }
        app.settle();
        assert!(app.screen().shows("Menus 0"));
    }

    #[test]
    fn an_accessibility_long_click_opens_the_current_program_without_a_touch() {
        use nsh_core::{EventKind, EventPayload, PayloadValue};
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<CatalogRowFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let live = "role:cell[Original listing]";
        app.wait_for(live).unwrap();
        let cell = app.screen().id(live).unwrap();
        app.engine().control().dispatch_event(
            cell,
            EventKind::AccessibilityAction,
            EventPayload::Map(vec![("actionName", PayloadValue::Str("longpress".into()))]),
        );
        app.settle();
        assert!(app.screen().shows("Menus 1"));
    }

    #[test]
    fn a_program_hold_cannot_follow_a_replaced_listing_or_a_recycled_slot() {
        use nsh_core::{EventKind, EventPayload};
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<CatalogRowFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let live = "role:cell[Original listing]";
        app.wait_for(live).unwrap();
        for change in ["Release", "Publish catalog", "Scroll", "Revise"] {
            let old = app.screen().id(live).unwrap();
            app.engine()
                .control()
                .dispatch_event(old, EventKind::PressDown, EventPayload::None);
            match change {
                "Release" => app.engine().control().dispatch_event(
                    old,
                    EventKind::PressUp,
                    EventPayload::None,
                ),
                "Publish catalog" => {
                    app.press("text:Publish catalog").unwrap();
                    app.wait_for("label:Version 1 Channel 1").unwrap();
                }
                "Scroll" => {
                    app.press("text:Scroll").unwrap();
                    app.wait_for_gone(live, std::time::Duration::from_secs(2))
                        .unwrap();
                }
                _ => {
                    app.press("text:Revise").unwrap();
                    app.wait_for("role:cell[New listing]").unwrap();
                }
            }
            app.engine()
                .control()
                .dispatch_event(old, EventKind::LongPress, EventPayload::None);
            app.settle();
            assert!(app.screen().shows("Menus 0"), "{change}");
            if change == "Scroll" {
                app.press("text:Return to live").unwrap();
                app.wait_for(live).unwrap();
            }
        }
        app.long_press("role:cell[New listing]").unwrap();
        app.wait_for("text:Menus 1").unwrap();
    }

    #[test]
    fn a_catalog_only_republication_invalidates_old_row_events() {
        use nsh_core::{EventKind, EventPayload};
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<CatalogRowFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("label:Version 0 Channel 1").unwrap();
        let old = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some("guide-channel"))
            .unwrap()
            .id;
        app.press("text:Publish catalog").unwrap();
        app.wait_for("label:Version 1 Channel 1").unwrap();
        app.engine()
            .control()
            .dispatch_event(old, EventKind::Press, EventPayload::None);
        app.settle();
        assert!(app.screen().shows("Not watched"));
        app.press("label:Version 1 Channel 1").unwrap();
        app.wait_for("text:Watched 0").unwrap();
    }
}
