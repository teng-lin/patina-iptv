//! The Sports destination uses the normal window's video rectangle and guide style.

mod agenda;
mod timeline;

use iptv_core::sports::{Event, EventStatus, WatchStatus};
use iptv_presentation::browse::RailItem;
use iptv_presentation::sports::{GroupKey, Scores};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{HEADER_TIMES, HEADER_TITLE, LIST_ITEM, MEDIUM, SANS};
use crate::kit::i18n::{tr, trf};
use crate::kit::layout::{COLUMN_GAP, GuideHeader, PREVIEW_MARGIN};
use crate::kit::list_rows::{self, Mark};
use crate::kit::scale::Scale;
use crate::kit::sports_words::{event_time, kickoff_time, league_name, watch_label};
use crate::kit::ui_kit::{self, TOUCH, round_back};
use crate::stores::sports::{
    ChannelNotice, FixtureCoverage, GuideCoverage, Pane, PlaybackIntent, SportsControl, SportsStore,
};
use crate::theme::{BRIGHT_TEXT, RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

const GROUP_WIDTH: f32 = 234.0;
const WHITE: u32 = 0xFFFFFF;

#[derive(Clone)]
pub(crate) struct Preview<L, P, N> {
    pub layout: L,
    pub playing: P,
    pub label: N,
    pub fixture: Option<ImageSrc>,
}

pub(crate) fn layer(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    let Preview {
        layout,
        playing,
        label,
        fixture,
    } = preview;
    let preview = Preview {
        layout: move || {
            let guide = layout();
            if guide.stacked() && !playing() {
                GuideHeader::side_by_side(size)
            } else {
                guide
            }
        },
        playing,
        label,
        fixture,
    };
    let modal =
        computed(move || matches!(store.pane(), Pane::StartOver(..) | Pane::FixtureConsent(_)));
    view()
        .test_id("sports-screen")
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
        .bg(move || {
            if playing() {
                rgba(0)
            } else {
                rgb(kit.with_theme(|theme| theme.background.window))
            }
        })
        .accessibility_elements_hidden(covered)
        .child(
            view()
                .flex_1()
                .accessibility_elements_hidden(move || modal.get())
                .pointer_events(move || {
                    if modal.get() {
                        PointerEvents::None
                    } else {
                        PointerEvents::Auto
                    }
                })
                .child({
                    let landscape = preview.clone();
                    when(crate::kit::layout::sports_agenda, move || {
                        agenda::content(store, kit, touch, size, preview.clone())
                    })
                    .otherwise(move || wide_content(store, kit, touch, size, landscape.clone()))
                }),
        )
        .child(when(
            move || modal.get(),
            move || dialog(store, kit, touch, size),
        ))
}

fn wide_content(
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
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(header(store, kit, touch, size, preview))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .bg(move || rgb(kit.with_theme(|theme| theme.background.window)))
                .child(when(
                    move || !store.exploring(),
                    move || navigation(store, kit, touch, size, layout),
                ))
                .child(groups(store, kit, touch, size))
                .child(
                    view().flex_1().min_w(px(0.0)).child(
                        when(
                            move || has_timeline_content(store),
                            move || timeline::grid(store, kit, touch, size),
                        )
                        .otherwise(move || empty(store, size)),
                    ),
                ),
        )
}

fn has_timeline_content(store: SportsStore) -> bool {
    let group = store.focus().group;
    !store.group_events(&group).is_empty() || !store.absences(&group).is_empty()
}

fn navigation(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    layout: impl Fn() -> GuideHeader + Copy + 'static,
) -> View {
    use crate::kit::navigation_rail::{self as rail, ItemState};

    let items = computed(move || store.rail_items());
    let expanded = move || matches!(store.pane(), Pane::Rail(_));
    let height = move || {
        let inset = safe_area();
        let available = crate::kit::viewport::size().height.0
            - layout().height
            - inset.top.0
            - inset.bottom.0
            - 16.0;
        rail::item_height_for(available, items.with(Vec::len))
    };
    let part = move |bottom| {
        view().child(dynamic(move || {
            view().children(
                items
                    .get()
                    .into_iter()
                    .filter(move |item| item.at_bottom() == bottom)
                    .map(move |item| {
                        rail::item_button(
                            kit,
                            touch,
                            size,
                            item,
                            ItemState {
                                visible: || true,
                                expanded,
                                focused: move || store.pane() == Pane::Rail(item),
                                selected: move || item == RailItem::Sports,
                                height,
                            },
                            move || store.choose_destination(item),
                        )
                    }),
            )
        }))
    };
    view()
        .test_id("sports-navigation-rail")
        .w(move || {
            px(if expanded() {
                size.of(rail::RAIL_OPEN_W)
            } else {
                rail::RAIL_W
            })
        })
        .flex_shrink_0()
        .overflow_hidden()
        .py(px(8.0))
        .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
        .child(part(false))
        .child(view().flex_1())
        .child(part(true))
}

fn header(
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
    view()
        .min_h(move || px(layout().height))
        .p(px(PREVIEW_MARGIN))
        .flex_row()
        .gap(move || size.px(COLUMN_GAP))
        .child(preview_card(store, kit, touch, size, preview))
        .child(header_details(store, kit, touch, size))
}

fn preview_card(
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
    let Preview {
        layout,
        playing,
        label,
        fixture,
    } = preview;
    let idle = move || !playing();
    let fixture_art = fixture.is_some();
    let can_open = move || playing() && !fixture_art;
    let video = view()
        .test_id("sports-preview")
        .w(move || px(layout().preview.0))
        .h(move || px(layout().preview.1))
        .overflow_hidden()
        .rounded(px(10.0))
        .items_center()
        .justify_center()
        .role(AccessibilityRole::Button)
        .label(|| tr("Back to the player"))
        .accessibility_state(move || AccessibilityState {
            disabled: !can_open(),
            ..Default::default()
        })
        .on_press(move || {
            if can_open() {
                touch.notify();
                store.key(iptv_nav::Action::ReturnToPlayer);
            }
        })
        .bg(move || {
            if idle() {
                rgb(kit.with_theme(|t| t.guide().cell))
            } else {
                rgba(0)
            }
        })
        .child(fixture.map(|src| {
            image(src)
                .absolute()
                .inset_0()
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover)
                .accessible(false)
        }))
        .child(when(idle, move || {
            secondary(size, || tr("Nothing playing").to_owned())
        }))
        .child(when(playing, move || {
            view()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .px(move || size.px(10.0))
                .py(move || size.px(4.0))
                .bg(tint(0, 170))
                .pointer_events(PointerEvents::None)
                .child(
                    secondary(size, move || {
                        if store.scores() == Scores::Hidden && !fixture_art {
                            tr("Current preview").to_owned()
                        } else {
                            label()
                        }
                    })
                    .number_of_lines(1),
                )
        }));
    view().flex_shrink_0().child(video).child(
        round_back(
            TOUCH,
            0.0,
            move || tint(kit.with_theme(|theme| theme.background.panel), 0xE0),
            || tr("Back"),
            move || {
                touch.notify();
                store.back();
            },
        )
        .test_id("sports-corner-back")
        .focusable(true)
        .absolute()
        .left(px(20.0 - PREVIEW_MARGIN))
        .top(px(16.0 - PREVIEW_MARGIN)),
    )
}

fn channel_notice_text(notice: ChannelNotice) -> &'static str {
    match notice {
        ChannelNotice::ListingEnded => tr("The guide listing has ended"),
        ChannelNotice::NoChannel => tr("Not on your channels"),
        ChannelNotice::Possible => watch_label(WatchStatus::Possible),
    }
}

fn hub_event_time(event: &Event, scores: Scores) -> String {
    if event.status != EventStatus::Postponed {
        return event_time(event, scores);
    }
    let status = tr("Postponed · New date pending");
    let Some(kickoff) = event.interval.map(|range| kickoff_time(range.start())) else {
        return status.to_owned();
    };
    let original = trf("Originally {time}", &[("time", kickoff.as_str().into())]);
    format!("{status}\n{original}")
}

fn header_details(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let focused = computed(move || store.focus().event.and_then(|key| store.event(&key)));
    let absence = computed(move || {
        let focus = store.focus();
        if focus.event.is_some() {
            return None;
        }
        let row = focus.row?;
        store
            .absences(&focus.group)
            .into_iter()
            .find(|absence| absence.row_key() == row)
    });
    let absence_words = computed(move || {
        absence.with(|absence| absence.as_ref().map(|absence| store.absence_text(absence)))
    });
    view()
        .flex_1()
        .min_w(px(0.0))
        .gap(move || size.px(6.0))
        .child(
            text(move || {
                focused.with(|event| {
                    event.as_ref().map_or_else(
                        || tr("Sports").to_owned(),
                        |event| league_name(&event.league).to_owned(),
                    )
                })
            })
            .font_family(SANS)
            .text_size(move || size.text_px(HEADER_TIMES))
            .text_color(move || rgb(kit.with_theme(|theme| theme.accent.light))),
        )
        .child(
            title(size, move || {
                focused.with(|event| {
                    event.as_ref().map_or_else(
                        || {
                            absence.with(|absence| {
                                absence.as_ref().map_or_else(
                                    || group_label(&store.focus().group),
                                    |absence| absence.team.name.clone(),
                                )
                            })
                        },
                        |event| display_title(store, event),
                    )
                })
            })
            .test_id("sports-focused-event"),
        )
        .child(
            secondary(size, move || {
                focused.with(|event| {
                    event.as_ref().map_or_else(
                        || {
                            absence_words.with(|words| {
                                words
                                    .as_ref()
                                    .map_or_else(String::new, |(status, _)| (*status).to_owned())
                            })
                        },
                        |event| hub_event_time(event, store.scores()),
                    )
                })
            })
            .test_id("sports-event-time"),
        )
        .child(when(
            move || {
                focused.with(|event| {
                    event
                        .as_ref()
                        .is_none_or(|event| event.status != EventStatus::Postponed)
                })
            },
            move || {
                secondary(size, move || {
                    focused.with(|event| {
                        event.as_ref().map_or_else(
                            || {
                                absence_words.with(|words| {
                                    words
                                        .as_ref()
                                        .and_then(|(_, next)| next.clone())
                                        .unwrap_or_default()
                                })
                            },
                            |event| {
                                if store.channel_notice(event) == Some(ChannelNotice::ListingEnded)
                                {
                                    return channel_notice_text(ChannelNotice::ListingEnded)
                                        .to_owned();
                                }
                                store.first_channel(&event.key).map_or_else(
                                    || tr("Not on your channels").to_owned(),
                                    |(channel, status)| {
                                        format!("{channel} · {}", watch_label(status))
                                    },
                                )
                            },
                        )
                    })
                })
                .test_id("sports-watch-state")
            },
        ))
        .child(when(
            move || {
                !store.load_state().empty_favorites
                    && store.fixtures().enabled
                    && store.snapshot().fixture_status == FixtureCoverage::Stale
            },
            move || {
                secondary(size, || {
                    tr("Fixture coverage is incomplete or out of date").to_owned()
                })
            },
        ))
        .child(actions(store, touch, size))
}

fn actions(store: SportsStore, touch: TouchHook, size: Scale) -> impl IntoElement {
    dynamic(move || {
        view()
            .w_full()
            .min_w(px(0.0))
            .flex_row()
            .flex_wrap()
            .gap(move || size.px(6.0))
            .children(store.controls().into_iter().map(move |action| {
                let label_action = action.clone();
                let selected = action.clone();
                control(
                    size,
                    touch,
                    move || control_label(&label_action, store),
                    move || store.pane() == Pane::Controls(selected.clone()),
                    move || store.control(action.clone()),
                )
                .flex_shrink_0()
                .max_w(percentage(1.0))
            }))
    })
}

fn groups(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .test_id("sports-groups")
        .w(move || size.px(GROUP_WIDTH))
        .flex_shrink_0()
        .px(move || size.px(8.0))
        .pb(move || size.px(4.0))
        .child(scroll().flex_1().scrollbar(false).child(dynamic(move || {
            view().children(store.groups().into_iter().map(move |group| {
                let g = group.clone();
                let selected = computed(move || store.focus().group == g);
                let group_name = group.clone();
                let visible_name = group.clone();
                let menu_group = group.clone();
                let options = move || {
                    touch.notify();
                    store.open_group_options(menu_group.clone());
                };
                list_rows::row(size, list_rows::ROW, move || {
                    Mark::of(
                        selected.get() && store.pane() == Pane::Groups,
                        selected.get(),
                    )
                })
                .role(AccessibilityRole::Tab)
                .label(move || group_label(&group_name))
                .accessibility_state(move || AccessibilityState {
                    selected: selected.get(),
                    ..Default::default()
                })
                .on_press(move || {
                    touch.notify();
                    store.select_group(group.clone());
                })
                .on_long_press(options.clone())
                .on_context_menu(move |_: &nsh_core::ContextMenuEvent| options())
                .child(
                    list_rows::name(size, move || group_label(&visible_name)).text_color(
                        move || {
                            if selected.get() && store.pane() != Pane::Groups {
                                rgb(kit.with_theme(|theme| theme.accent.light))
                            } else {
                                Mark::of(selected.get(), false).text()
                            }
                        },
                    ),
                )
            }))
        })))
}

fn empty(store: SportsStore, size: Scale) -> View {
    view()
        .test_id("sports-empty")
        .p(move || size.px(24.0))
        .gap(move || size.px(12.0))
        .items_start()
        .child(title(size, move || {
            let state = store.load_state();
            if state.empty_favorites {
                return tr("No favorites yet").to_owned();
            }
            let snapshot = store.snapshot();
            let text = if matches!(store.pane(), Pane::FixtureConsent(_)) {
                tr("Sports schedules and scores are off")
            } else if store.exploring()
                && store.fixtures().enabled
                && snapshot.fixture_status == FixtureCoverage::Complete
            {
                tr("No games scheduled in this window")
            } else if store.exploring()
                && store.fixtures().enabled
                && matches!(
                    snapshot.fixture_status,
                    FixtureCoverage::Stale | FixtureCoverage::Partial
                )
            {
                tr("Fixture coverage is incomplete or out of date")
            } else if store.exploring() && store.fixtures().enabled {
                if state.loading {
                    tr("Loading sports fixtures…")
                } else {
                    tr("Sports fixtures are unavailable")
                }
            } else if state.loading {
                tr("Reading sports airings…")
            } else if state.failed || snapshot.guide == GuideCoverage::Stale {
                tr("Sports guide data may be out of date")
            } else if snapshot.guide == GuideCoverage::Complete {
                tr("No sports airings listed on your channels")
            } else {
                tr("Sports guide coverage is unavailable")
            };
            text.to_owned()
        }))
}

fn dialog(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    view()
        .test_id("sports-dialog")
        .absolute()
        .inset_0()
        .child(confirmation(store, kit, touch, size))
}

fn confirmation(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    view()
        .absolute()
        .inset_0()
        .bg(tint(0, 170))
        .items_center()
        .justify_center()
        .child(dynamic(move || match store.pane() {
            Pane::FixtureConsent(at) => Some(fixture_consent(store, kit, touch, size, at)),
            Pane::StartOver(option, at, _, matchup) => {
                let live = option.clone();
                Some(
                    ui_kit::dialog_card_kit(kit, size, 540.0)
                        .test_id("sports-details")
                        .child(
                            title(size, move || matchup.clone())
                                .number_of_lines(4)
                                .test_id("sports-details-title"),
                        )
                        .child(secondary(size, || {
                            tr("How would you like to watch?").to_owned()
                        }))
                        .child(
                            view()
                                .test_id("sports-start-over")
                                .flex_row()
                                .flex_wrap()
                                .gap(move || size.px(8.0))
                                .child(control(
                                    size,
                                    touch,
                                    || tr("Start from beginning").to_owned(),
                                    move || at == 0,
                                    move || {
                                        store.play(option.clone(), PlaybackIntent::StartOver, true)
                                    },
                                ))
                                .child(control(
                                    size,
                                    touch,
                                    || tr("Watch live").to_owned(),
                                    move || at == 1,
                                    move || store.play(live.clone(), PlaybackIntent::Live, true),
                                )),
                        )
                        .child(control(
                            size,
                            touch,
                            || tr("Back").to_owned(),
                            || false,
                            move || store.back(),
                        )),
                )
            }
            _ => None,
        }))
}

fn fixture_consent(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale, at: usize) -> View {
    view()
        .test_id("sports-fixture-consent")
        .w(move || {
            percentage(if crate::kit::layout::sports_agenda() {
                0.94
            } else {
                0.68
            })
        })
        .max_w(px(760.0))
        .rounded(px(RADIUS))
        .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
        .p(move || size.px(22.0))
        .gap(move || size.px(10.0))
        .child(title(size, move || {
            if store.fixtures().espn {
                tr("Enable fixture data from ESPN?").to_owned()
            } else {
                tr("Enable sports fixture data?").to_owned()
            }
        }))
        .child(secondary(size, || {
            tr("Sports schedules and scores use league and date queries.").to_owned()
        }))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(8.0))
                .child(control(
                    size,
                    touch,
                    || tr("Cancel").to_owned(),
                    move || at == 0,
                    move || store.back(),
                ))
                .child(control(
                    size,
                    touch,
                    || tr("Enable fixture data").to_owned(),
                    move || at == 1,
                    move || store.enable_fixtures(),
                )),
        )
}

fn control(
    size: Scale,
    touch: TouchHook,
    label: impl Fn() -> String + Clone + 'static,
    focused: impl Fn() -> bool + Clone + 'static,
    press: impl Fn() + 'static,
) -> View {
    let selected = focused.clone();
    let mark = computed(move || Mark::of(focused(), true));
    view()
        .min_h(move || {
            let height = size.px(40.0);
            if crate::kit::layout::sports_agenda()
                || crate::wiring::device::handheld(crate::wiring::device::host().form_factor)
            {
                height.max(px(TOUCH))
            } else {
                height
            }
        })
        .px(move || size.px(12.0))
        .py(move || size.px(4.0))
        .justify_center()
        .rounded(px(RADIUS))
        .bg(move || mark.get().bg())
        .role(AccessibilityRole::Button)
        .label(label.clone())
        .focusable(true)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..Default::default()
        })
        .on_press(move || {
            touch.notify();
            press();
        })
        .child(
            text(label)
                .number_of_lines(1)
                .text_overflow(nsh_core::EllipsizeMode::Tail)
                .font_family(SANS)
                .text_size(move || size.text_px(LIST_ITEM))
                .text_color(move || mark.get().text()),
        )
}

fn title(size: Scale, label: impl Fn() -> String + 'static) -> Text {
    text(label)
        .font_family(SANS)
        .font_weight(MEDIUM)
        .text_size(move || size.text_px(HEADER_TITLE))
        .text_color(rgb(BRIGHT_TEXT))
        .number_of_lines(2)
}

fn secondary(size: Scale, label: impl Fn() -> String + 'static) -> Text {
    text(label)
        .font_family(SANS)
        .text_size(move || size.text_px(HEADER_TIMES))
        .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
        .number_of_lines(2)
}

pub(super) fn group_label(group: &GroupKey) -> String {
    crate::kit::sports_words::group_label(group)
}

fn display_title(store: SportsStore, event: &Event) -> String {
    let snapshot = store.snapshot();
    let roles = snapshot
        .venue_roles
        .get(&event.key)
        .map_or(&[][..], |r| &r[..]);
    let label = snapshot.fixture_labels.get(&event.key).map(String::as_str);
    crate::kit::sports_fit::full_title(event, roles, label)
}

fn control_label(control: &SportsControl, store: SportsStore) -> String {
    match control {
        SportsControl::Now => tr("Now"),
        SportsControl::Search if store.load_state().empty_favorites => tr("Find a team or league"),
        SportsControl::Search => tr("Search"),
        SportsControl::Scores if store.scores() == Scores::Visible => tr("Hide scores"),
        SportsControl::Scores => tr("Show scores"),
        SportsControl::AddPlaylist => tr("Add a playlist"),
        SportsControl::Settings => tr("Settings"),
        SportsControl::Refresh if store.exploring() => tr("Update fixtures"),
        SportsControl::Refresh => tr("Update guide"),
        SportsControl::Next(_) => tr("Next game"),
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::sports::{Hooks, Snapshot};
    use iptv_core::sports::{Interval, LeagueKey, Team, TeamKey};
    use nsh_core::element::{Runtime, create_root};

    #[test]
    fn wide_timeline_stays_visible_when_the_only_row_is_a_bye() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let window = Interval::new(0, 7_200).unwrap();
            let store = SportsStore::new(Hooks::default(), 3_600, window, window);
            assert!(!has_timeline_content(store));

            let team = Team {
                key: TeamKey("generated-team".into()),
                name: "Generated Team".into(),
                initials: "GT".into(),
                short_name: None,
            };
            let league = LeagueKey("nfl".into());
            let mut snapshot = Snapshot {
                complete_fixture_windows: [(league.clone(), window)].into(),
                directory: [(league, vec![team.clone()])].into(),
                ..Snapshot::default()
            };
            snapshot.follows.teams.insert(team.key);
            store.publish(Some(snapshot));
            assert!(has_timeline_content(store));
        });
        owner.dispose();
    }
}
