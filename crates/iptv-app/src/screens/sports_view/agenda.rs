//! A single scrollable schedule for narrow windows and handheld devices.

use iptv_core::sports::{Event, EventKey, WatchStatus};
use iptv_presentation::{
    browse::RailItem,
    sports::{Absence, Row, RowKey, fit_matchup},
};
use nsh_core::prelude::*;

use super::{
    Preview, control, control_label, display_title, empty, group_label, preview_card, secondary,
    timeline::team_logo,
};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, MEDIUM, SANS, text_size_to_fit, text_width};
use crate::kit::i18n::{tr, trf};
use crate::kit::layout::{GuideHeader, PREVIEW_MARGIN};
use crate::kit::scale::Scale;
use crate::kit::sports_words::{event_time, watch_label};
use crate::kit::ui_kit;
use crate::stores::sports::{AgendaAction, ChoiceOrder, OpenEventFrom, Pane, SportsStore};
use crate::theme::{BRIGHT_TEXT, RADIUS};

#[derive(Clone, PartialEq, Eq)]
enum Entry {
    Game(Event),
    Absence(Absence),
}

fn agenda_entries(store: SportsStore) -> Vec<Entry> {
    let group = store.focus().group;
    let events = store.group_events(&group);
    let absences = store.absences(&group);
    if absences.is_empty() {
        return events.into_iter().map(Entry::Game).collect();
    }
    let mut rows = store.rows(&events, &absences).into_iter();
    let absence_card = |row: Row<'_>| row.absence.cloned().map(Entry::Absence);
    // Retain the agenda's game order and use the same order as remote focus for empty rows.
    let mut entries: Vec<_> = rows.by_ref().map_while(absence_card).collect();
    let remaining_absences: Vec<_> = rows.filter_map(absence_card).collect();
    entries.extend(events.into_iter().map(Entry::Game));
    entries.extend(remaining_absences);
    entries
}

pub(super) fn content(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
) -> View {
    let layout = preview.layout;
    let entries = computed(move || agenda_entries(store));
    let list_ref = element_ref();
    let last_pan = stored(store.pan_reset().0);
    let last_empty_row = stored(None);
    effect(move || {
        let (generation, _) = store.pan_reset();
        let focus = store.focus();
        let empty_row = focus
            .row
            .as_ref()
            .filter(|_| focus.event.is_none())
            .cloned();
        let panned = last_pan.with(|last| std::mem::replace(last, generation) != generation);
        let changed_row = last_empty_row.with(|last| {
            let changed = *last != empty_row;
            *last = empty_row;
            changed
        });
        if !panned && !changed_row {
            return;
        }
        untracked(|| {
            if let Some(index) = entries.with(|entries| {
                entries.iter().position(|entry| match entry {
                    Entry::Game(event) => focus.event.as_ref() == Some(&event.key),
                    Entry::Absence(absence) => {
                        focus.event.is_none()
                            && matches!(&focus.row, Some(RowKey::Team(team)) if team == &absence.team.key)
                    }
                })
            }) {
                list_ref.scroll_to_index(index as u32, percentage(0.0), px(0.0), false);
            }
        });
    });
    view()
        .test_id("sports-agenda")
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .p(px(PREVIEW_MARGIN))
                .flex_row()
                .gap(px(PREVIEW_MARGIN))
                .items_center()
                .child(preview_card(store, kit, touch, size, preview))
                .child(when(
                    move || !layout().stacked(),
                    move || super::title(size, || tr("Sports").to_owned()),
                )),
        )
        .child(
            view()
                .test_id("sports-agenda-body")
                .bg(move || rgb(kit.with_theme(|theme| theme.background.window)))
                .flex_1()
                .min_h(px(0.0))
                .child(when(
                    move || !store.exploring(),
                    move || navigation(store, kit, touch, size),
                ))
                .child(groups(store, touch, size))
                .child(actions(store, touch, size))
                .child(
                    when(
                        move || entries.with(Vec::is_empty),
                        move || empty(store, size),
                    )
                    .otherwise(move || {
                        list(
                            move || entries.with(Vec::len),
                            move |at| {
                                let entry = computed(move || {
                                    entries.with(|entries| entries.get(at.index()).cloned())
                                });
                                dynamic(move || {
                                    entry.get().map(|entry| match entry {
                                        Entry::Game(event) => card(store, kit, touch, size, event),
                                        Entry::Absence(absence) => {
                                            absence_card(store, kit, touch, size, absence)
                                        }
                                    })
                                })
                            },
                        )
                        .test_id("sports-agenda-events")
                        .element_ref(&list_ref)
                        .estimated_item_size(move || px((76.0 * size.get()).max(72.0)))
                        .flex_1()
                    }),
                ),
        )
}

fn navigation(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    use crate::kit::navigation_rail::{self as rail, ItemState};
    const TAB_WIDTH: f32 = 44.0;
    let rail_ref = element_ref();
    let items = computed(move || store.rail_items());
    let offset = signal(0.0_f32);
    let focused = computed(move || {
        let Pane::Rail(item) = store.pane() else {
            return None;
        };
        items.with(|items| items.iter().position(|candidate| *candidate == item))
    });
    effect(move || {
        if let Some(at) = focused.get() {
            let pitch = TAB_WIDTH + 2.0 * rail::ITEM_SIDE_MARGIN;
            let left = at as f32 * pitch;
            let width = crate::kit::viewport::size().width.0;
            let current = offset.get_untracked();
            let next = if left < current {
                left
            } else if left + pitch > current + width {
                left + pitch - width
            } else {
                return;
            };
            rail_ref.scroll_to(Point::new(px(next), px(0.0)), false);
        }
    });
    strip(size)
        .test_id("sports-navigation-rail")
        .element_ref(&rail_ref)
        .on_scroll(move |event: &ScrollEvent| offset.set(event.offset.x.0))
        .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
        .child(dynamic(move || {
            view()
                .flex_row()
                .children(items.get().into_iter().map(move |item| {
                    rail::item_button(
                        kit,
                        touch,
                        size,
                        item,
                        ItemState {
                            visible: || true,
                            expanded: || false,
                            focused: move || store.pane() == Pane::Rail(item),
                            selected: move || item == RailItem::Sports,
                            height: || 44.0,
                        },
                        move || store.choose_destination(item),
                    )
                    .w(move || {
                        px(if item == RailItem::Sports && ui_kit::touch_surface() {
                            ui_kit::TOUCH
                        } else {
                            TAB_WIDTH
                        })
                    })
                    .flex_shrink_0()
                }))
        }))
}

fn groups(store: SportsStore, touch: TouchHook, size: Scale) -> impl IntoElement {
    strip(size)
        .test_id("sports-agenda-groups")
        .child(dynamic(move || {
            row(size).children(store.groups().into_iter().map(move |group| {
                let label = group.clone();
                let selected = group.clone();
                let menu_group = group.clone();
                let options = move || {
                    touch.notify();
                    store.open_group_options(menu_group.clone());
                };
                control(
                    size,
                    touch,
                    move || group_label(&label),
                    move || store.focus().group == selected,
                    move || store.select_group(group.clone()),
                )
                .role(AccessibilityRole::Tab)
                .on_long_press(options.clone())
                .on_context_menu(move |_: &nsh_core::ContextMenuEvent| options())
                .flex_shrink_0()
            }))
        }))
}

fn actions(store: SportsStore, touch: TouchHook, size: Scale) -> impl IntoElement {
    strip(size)
        .test_id("sports-agenda-actions")
        .child(dynamic(move || {
            row(size).children(store.controls().into_iter().map(move |action| {
                let label = action.clone();
                control(
                    size,
                    touch,
                    move || control_label(&label, store),
                    || false,
                    move || store.control(action.clone()),
                )
                .flex_shrink_0()
            }))
        }))
}

fn strip(size: Scale) -> Scroll {
    scroll()
        .horizontal()
        .h(move || px(48.0_f32.max(size.of(40.0)) + 6.0))
        .flex_shrink_0()
        .scrollbar(false)
}

fn row(size: Scale) -> View {
    view()
        .flex_row()
        .px(px(PREVIEW_MARGIN))
        .gap(move || size.px(6.0))
}

fn absence_card(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    absence: Absence,
) -> View {
    let row = RowKey::Team(absence.team.key.clone());
    let selected = computed(move || {
        let focus = store.focus();
        focus.event.is_none() && focus.row.as_ref() == Some(&row)
    });
    let absence = stored(absence);
    let words = move || absence.with(|absence| store.absence_text(absence));
    let name = move || absence.with(|absence| absence.team.name.clone());
    view().px(px(PREVIEW_MARGIN)).py(px(3.0)).child(
        view()
            .test_id("sports-agenda-absence")
            .role(AccessibilityRole::Button)
            .label(name)
            .hint(words)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .focusable(true)
            .min_h(px(66.0))
            .p(move || size.px(12.0))
            .gap(move || size.px(3.0))
            .rounded(px(RADIUS))
            .bg(move || rgb(kit.with_theme(|theme| theme.guide().cell)))
            .on_press(move || {
                touch.notify();
                let team = absence.with(|absence| absence.team.key.clone());
                store.activate_team(&team);
            })
            .child(
                text(name)
                    .font_family(SANS)
                    .font_weight(MEDIUM)
                    .text_size(move || size.text_px(LIST_ITEM))
                    .text_color(move || {
                        rgb(if selected.get() {
                            kit.with_theme(|theme| theme.accent.light)
                        } else {
                            BRIGHT_TEXT
                        })
                    }),
            )
            .child(secondary(size, words)),
    )
}

fn card(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale, event: Event) -> View {
    let selected_key = event.key.clone();
    let selected = computed(move || store.focus().event.as_ref() == Some(&selected_key));
    let event_key = event.key.clone();
    let schedule_key = event.key.clone();
    let watch_state = computed(move || watch_state(store, &schedule_key));
    let label = event.clone();
    let context_key = event.key.clone();
    let more_name = event.clone();
    let options = move || {
        touch.notify();
        store.open_event(&context_key, OpenEventFrom::Agenda(AgendaAction::Details));
    };
    let participants = stored(event.clone());
    let width = signal(0.0_f32);
    let teams = dynamic(move || {
        participants.with(|event| {
            let snapshot = store.snapshot();
            let roles = snapshot
                .venue_roles
                .get(&event.key)
                .map_or(&[][..], |r| &r[..]);
            let matchup = event.matchup(roles);
            let displayed = match (matchup.display_pair(), matchup.teams()) {
                (Some([first, second]), _) => vec![first.team, second.team],
                (None, [team]) => vec![team],
                _ => Vec::new(),
            };
            (!displayed.is_empty()).then(|| {
                view()
                    .flex_row()
                    .flex_shrink_0()
                    .gap(move || size.px(4.0))
                    .children(displayed.into_iter().map(|team| {
                        team_logo(store, kit, size, team, 44.0)
                            .h(move || px(size.text_scaled(38.0)))
                            .bg(move || rgb(kit.with_theme(|theme| theme.guide().row_cell)))
                    }))
            })
        })
    });
    let fitted_title = computed(move || {
        participants.with(|event| {
            let snapshot = store.snapshot();
            let roles = snapshot
                .venue_roles
                .get(&event.key)
                .map_or(&[][..], |r| &r[..]);
            let matchup = event.matchup(roles);
            let width = width.get();
            if width <= 0.0 || matchup.display_pair().is_none() {
                return display_title(store, event);
            }
            let measure = text_width(size, LIST_ITEM, SANS, 500);
            fit_matchup(matchup, true, |text| {
                text.lines().all(|line| measure(line) <= width)
            })
        })
    });
    view()
        .px(px(PREVIEW_MARGIN))
        .py(px(3.0))
        .flex_row()
        .items_center()
        .child(
            view()
                .test_id("sports-agenda-event")
                .role(AccessibilityRole::Button)
                .label(move || display_title(store, &label))
                .hint({
                    let event = event.clone();
                    move || {
                        let time = event_time(&event, store.scores());
                        if let Some(label) = watch_state.get() {
                            format!("{time} · {label}")
                        } else {
                            time
                        }
                    }
                })
                .accessibility_state(move || AccessibilityState {
                    selected: selected.get(),
                    ..Default::default()
                })
                .focusable(true)
                .min_h(px(66.0))
                .flex_1()
                .min_w(px(0.0))
                .p(move || size.px(12.0))
                .flex_row()
                .items_center()
                .gap(move || size.px(10.0))
                .rounded(px(RADIUS))
                .bg(move || rgb(kit.with_theme(|theme| theme.guide().cell)))
                .on_press(move || {
                    touch.notify();
                    store.open_event(&event_key, OpenEventFrom::Agenda(AgendaAction::Play));
                })
                .on_long_press(options.clone())
                .on_context_menu({
                    let options = options.clone();
                    move |_: &nsh_core::ContextMenuEvent| options()
                })
                .child(teams)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
                        .gap(move || size.px(3.0))
                        .child(
                            text(move || fitted_title.get())
                                .font_family(SANS)
                                .font_weight(MEDIUM)
                                .text_size(move || {
                                    if participants.with(|event| event.participants.len() == 2) {
                                        fitted_title.with(|text| {
                                            text_size_to_fit(
                                                size,
                                                LIST_ITEM,
                                                SANS,
                                                500,
                                                text,
                                                width.get(),
                                            )
                                        })
                                    } else {
                                        size.text_px(LIST_ITEM)
                                    }
                                })
                                .text_color(move || {
                                    rgb(if selected.get() {
                                        kit.with_theme(|theme| theme.accent.light)
                                    } else {
                                        BRIGHT_TEXT
                                    })
                                })
                                .number_of_lines(2),
                        )
                        .child(secondary(size, move || event_time(&event, store.scores())))
                        .child(when(
                            move || watch_state.get().is_some(),
                            move || {
                                secondary(size, move || {
                                    watch_state.get().unwrap_or_default().to_owned()
                                })
                                .test_id("sports-agenda-watch-state")
                                .accessible(false)
                            },
                        )),
                ),
        )
        .child(
            ui_kit::round_more(
                || 36.0,
                move || rgb(kit.with_theme(|theme| theme.guide().cell)),
                move || {
                    trf(
                        "More options for {name}",
                        &[("name", display_title(store, &more_name).as_str().into())],
                    )
                },
                options,
            )
            .test_id("sports-agenda-options")
            .flex_shrink_0()
            .ml(px(4.0)),
        )
}

fn watch_state(store: SportsStore, event: &EventKey) -> Option<&'static str> {
    if !store.schedule_only(event) {
        return None;
    }
    let now = store.now();
    let possible = store
        .choices(event, ChoiceOrder::SNAPSHOT)
        .iter()
        .any(|choice| {
            choice.in_schedule
                && choice.option.status == WatchStatus::Possible
                && choice.option.airing.contains(now)
        });
    Some(if possible {
        watch_label(WatchStatus::Possible)
    } else {
        tr("Not on your channels")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_core::sports::{Interval, LeagueKey, Team, TeamKey};
    use iptv_nav::Action;
    use iptv_presentation::sports::GroupKey;
    use nsh_core::element::{Runtime, create_root};

    use crate::stores::sports::{Choice, Hooks, Snapshot};
    use iptv_core::{live::Identity, sports::WatchOption};

    #[test]
    fn empty_agenda_cards_follow_remote_row_order() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let window = Interval::new(0, 200).unwrap();
            let nfl = LeagueKey("nfl".into());
            let store = SportsStore::new(Hooks::default(), 100, window, window);
            store.show(false);
            let roster: Vec<_> = ["Oak", "Birch"]
                .into_iter()
                .map(|name| Team {
                    key: TeamKey(format!("nfl:{}", name.to_lowercase())),
                    name: name.into(),
                    initials: name[..2].to_uppercase(),
                    short_name: None,
                })
                .collect();
            store.publish(Some(Snapshot {
                complete_fixture_windows: [(nfl.clone(), window)].into(),
                directory: [(nfl.clone(), roster)].into(),
                ..Snapshot::default()
            }));
            store.select_group(GroupKey::League(nfl));
            let names: Vec<_> = agenda_entries(store)
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Absence(absence) => Some(absence.team.name),
                    Entry::Game(_) => None,
                })
                .collect();
            assert_eq!(names, ["Birch", "Oak"]);
            assert_eq!(
                store.focus().row,
                Some(RowKey::Team(TeamKey("nfl:birch".into())))
            );
            store.key(Action::MoveDown);
            assert_eq!(
                store.focus().row,
                Some(RowKey::Team(TeamKey("nfl:oak".into())))
            );
        });
        owner.dispose();
    }

    #[test]
    fn agenda_distinguishes_a_possible_airing_from_no_channel() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let window = Interval::new(0, 7_200).unwrap();
            let store = SportsStore::new(Hooks::default(), 3_600, window, window);
            let event = EventKey("generated-event".into());
            let mut snapshot = Snapshot {
                fixture_events: [event.clone()].into(),
                ..Snapshot::default()
            };
            store.publish(Some(snapshot.clone()));
            assert_eq!(watch_state(store, &event), Some("Not on your channels"));

            snapshot.options.push(Choice {
                option: WatchOption {
                    event: event.clone(),
                    channel: Identity {
                        source: 1,
                        incarnation: "fixture".into(),
                        channel: "generated-channel".into(),
                    },
                    airing: window,
                    revision: "fixture".into(),
                    name: "Generated Channel".into(),
                    status: WatchStatus::Possible,
                },
                source: "Fixture".into(),
                in_schedule: true,
                start_over: false,
                plays: 0,
                number: None,
                listing: None,
            });
            store.publish(Some(snapshot));
            assert_eq!(watch_state(store, &event), Some("Not sure which channel"));
        });
        owner.dispose();
    }
}
