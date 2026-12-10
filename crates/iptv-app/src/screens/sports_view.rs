//! The Sports destination uses the normal window's video rectangle and guide style.

mod agenda;
mod timeline;

use iptv_core::sports::{Event, WatchOption};
use iptv_presentation::sports::{GroupKey, Scores};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{HEADER_TIMES, HEADER_TITLE, LIST_ITEM, MEDIUM, SANS};
use crate::kit::i18n::{tr, trf};
use crate::kit::layout::{COLUMN_GAP, GuideHeader, PREVIEW_MARGIN};
use crate::kit::list_rows::{self, Mark};
use crate::kit::scale::Scale;
use crate::kit::sports_words::{event_time, league_name, sport_title, watch_label};
use crate::kit::ui_kit::{TOUCH, round_back};
use crate::stores::sports::{
    DetailsAction, FixtureConsent, FixtureCoverage, FollowState, GuideCoverage, Pane,
    PlaybackIntent, REMINDER_LEAD_MINUTES, ReminderEdit, SportsControl, SportsFollow, SportsStore,
    details_index,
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
    let modal = computed(move || {
        matches!(
            store.pane(),
            Pane::Details(..) | Pane::StartOver(..) | Pane::FixtureConsent(_)
        )
    });
    view()
        .test_id("sports-screen")
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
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
                .child(groups(store, kit, touch, size))
                .child(
                    view().flex_1().min_w(px(0.0)).child(
                        when(
                            move || !store.group_events(&store.focus().group).is_empty(),
                            move || timeline::grid(store, kit, touch, size),
                        )
                        .otherwise(move || empty(store, size)),
                    ),
                ),
        )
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
        .h(move || px(layout().height))
        .p(px(PREVIEW_MARGIN))
        .flex_row()
        .gap(move || size.px(COLUMN_GAP))
        .child(preview_card(store, kit, touch, size, preview, false))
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
    agenda: bool,
) -> View {
    let Preview {
        layout,
        playing,
        label,
        fixture,
    } = preview;
    let idle = move || !playing();
    let fixture_art = fixture.is_some();
    view()
        .test_id("sports-preview")
        .w(move || px(layout().preview.0))
        .h(move || px(layout().preview.1))
        .overflow_hidden()
        .rounded(px(10.0))
        .items_center()
        .justify_center()
        .flex_shrink_0()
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
        .child(
            round_back(
                TOUCH,
                0.0,
                move || tint(kit.with_theme(|theme| theme.background.panel), 0xE0),
                || tr("Back"),
                move || {
                    touch.notify();
                    if agenda {
                        store.back_from_agenda();
                    } else {
                        store.back();
                    }
                },
            )
            .test_id("sports-corner-back")
            .focusable(true)
            .absolute()
            .left(px(20.0 - PREVIEW_MARGIN))
            .top(px(16.0 - PREVIEW_MARGIN)),
        )
        .child(when(playing, move || {
            view()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .px(move || size.px(10.0))
                .py(move || size.px(4.0))
                .bg(tint(0, 170))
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
        }))
}

fn header_details(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let focused = computed(move || store.focus().event.and_then(|key| store.event(&key)));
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
                        || group_label(&store.focus().group),
                        |event| display_title(store, event),
                    )
                })
            })
            .test_id("sports-focused-event"),
        )
        .child(
            secondary(size, move || {
                focused.with(|event| {
                    event
                        .as_ref()
                        .map_or_else(String::new, |event| event_time(event, store.scores()))
                })
            })
            .test_id("sports-event-time"),
        )
        .child(
            secondary(size, move || {
                focused.with(|event| {
                    event.as_ref().map_or_else(String::new, |event| {
                        if store.schedule_only(&event.key) {
                            return tr("Schedule only · No verified local channel").to_owned();
                        }
                        let choices = store.choices(&event.key);
                        choices.first().map_or_else(
                            || tr("No verified local channel").to_owned(),
                            |choice| {
                                format!(
                                    "{} · {}",
                                    channel_name(store, &choice.option),
                                    watch_label(choice.option.status)
                                )
                            },
                        )
                    })
                })
            })
            .test_id("sports-watch-state"),
        )
        .child(when(
            move || {
                store.fixture_enabled()
                    && matches!(
                        store.snapshot().fixture_status,
                        FixtureCoverage::Stale | FixtureCoverage::Partial
                    )
            },
            move || {
                secondary(size, || {
                    tr("Fixture coverage is incomplete or out of date").to_owned()
                })
            },
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(6.0))
                .child(dynamic(move || {
                    view()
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
                        }))
                })),
        )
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
            let (loading, failed) = store.load_state();
            let snapshot = store.snapshot();
            let text = if store.exploring()
                && store.fixture_enabled()
                && snapshot.fixture_status == FixtureCoverage::Complete
            {
                tr("No games scheduled in this window")
            } else if store.exploring()
                && store.fixture_enabled()
                && matches!(
                    snapshot.fixture_status,
                    FixtureCoverage::Stale | FixtureCoverage::Partial
                )
            {
                tr("Fixture coverage is incomplete or out of date")
            } else if store.exploring() && store.fixture_enabled() {
                if loading {
                    tr("Loading sports fixtures…")
                } else {
                    tr("Sports fixtures are unavailable")
                }
            } else if loading {
                tr("Reading sports airings…")
            } else if failed || snapshot.guide == GuideCoverage::Stale {
                tr("Sports guide data may be out of date")
            } else if store.focus().group == GroupKey::Following {
                tr("Follow a team or league from Game details")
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
        .bg(tint(0, 170))
        .items_center()
        .justify_center()
        .child(dynamic(move || {
            let pane = store.pane();
            if let Pane::FixtureConsent(at) = pane {
                return Some(fixture_consent(store, kit, touch, size, at));
            }
            let (key, message) = match &pane {
                Pane::Details(key, _, failed) => (
                    key,
                    failed.then(|| tr("This airing changed or is unavailable")),
                ),
                Pane::StartOver(option, _, _) => {
                    (&option.event, Some(tr("How would you like to watch?")))
                }
                _ => return None,
            };
            let event = store.event(key);
            let title_text = event.as_ref().map_or_else(
                || tr("Game details").to_owned(),
                |event| display_title(store, event),
            );
            let time = event
                .as_ref()
                .map_or_else(String::new, |event| event_time(event, store.scores()));
            let mut content = view()
                .test_id("sports-details")
                .w(move || {
                    percentage(if crate::kit::layout::sports_agenda() {
                        0.94
                    } else {
                        0.65
                    })
                })
                .max_w(px(760.0))
                .max_h(percentage(0.85))
                .rounded(px(RADIUS))
                .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
                .p(move || size.px(22.0))
                .gap(move || size.px(10.0))
                .child(title(size, move || title_text.clone()).test_id("sports-details-title"))
                .child(secondary(size, move || time.clone()))
                .child(message.map(|message| secondary(size, move || message.to_owned())));
            match pane {
                Pane::Details(key, selected, _) => {
                    if store.schedule_only(&key) {
                        content = content.child(
                            secondary(size, || {
                                tr("Schedule only · No verified local channel").to_owned()
                            })
                            .test_id("sports-details-watch-state"),
                        );
                    }
                    let choices = store.choices(&key);
                    let actions = store.details_actions(&key);
                    let at = details_index(&actions, selected.as_ref());
                    content = content.child(
                        scroll()
                            .test_id("sports-details-actions")
                            .min_h(px(0.0))
                            .child(
                                view()
                                    .gap(move || size.px(6.0))
                                    .children(choices.into_iter().map(move |choice| {
                                        secondary(size, move || {
                                            format!(
                                                "{} · {} · {}",
                                                channel_name(store, &choice.option),
                                                if store.scores() == Scores::Visible {
                                                    choice.source.as_str()
                                                } else {
                                                    tr("Playlist")
                                                },
                                                watch_label(choice.option.status),
                                            )
                                        })
                                    }))
                                    .children(actions.into_iter().enumerate().map(
                                        |(index, action)| {
                                            let name = details_label(store, &key, &action);
                                            control(
                                                size,
                                                touch,
                                                move || name.clone(),
                                                move || index == at,
                                                move || store.details_action(action.clone()),
                                            )
                                        },
                                    )),
                            ),
                    );
                }
                Pane::StartOver(option, at, _) => {
                    let live = option.clone();
                    content = content.child(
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
                                move || store.play(option.clone(), PlaybackIntent::StartOver),
                            ))
                            .child(control(
                                size,
                                touch,
                                || tr("Watch live").to_owned(),
                                move || at == 1,
                                move || store.play(live.clone(), PlaybackIntent::Live),
                            )),
                    );
                }
                _ => {}
            }
            Some(
                content.child(
                    control(
                        size,
                        touch,
                        || tr("Back").to_owned(),
                        || false,
                        move || store.back(),
                    )
                    .flex_shrink_0(),
                ),
            )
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
            if store.espn_fixtures() {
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
                    move || store.fixture_consent(FixtureConsent::OptedIn),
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
            if crate::kit::layout::sports_agenda() {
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
    match group {
        GroupKey::Today => tr("Today").to_owned(),
        GroupKey::Following => tr("Following").to_owned(),
        GroupKey::League(league) => league_name(league).to_owned(),
        GroupKey::Edition(edition) => edition.clone(),
    }
}

fn display_title(store: SportsStore, event: &Event) -> String {
    store
        .snapshot()
        .fixture_labels
        .get(&event.key)
        .cloned()
        .unwrap_or_else(|| sport_title(event))
}

fn control_label(control: &SportsControl, store: SportsStore) -> String {
    match control {
        SportsControl::Details => tr("Game details"),
        SportsControl::Now => tr("Now"),
        SportsControl::Search => tr("Search"),
        SportsControl::Scores if store.scores() == Scores::Visible => tr("Hide scores"),
        SportsControl::Scores => tr("Show scores"),
        SportsControl::Fixtures if store.fixture_enabled() => tr("Disable fixture data"),
        SportsControl::Fixtures => tr("Enable fixture data"),
        SportsControl::AddPlaylist => tr("Add a playlist"),
        SportsControl::Refresh if store.exploring() => tr("Update fixtures"),
        SportsControl::Refresh => tr("Update guide"),
        SportsControl::Next(key) => {
            return store.event(key).map_or_else(
                || tr("Now").to_owned(),
                |event| {
                    trf(
                        "Next game · {event}",
                        &[("event", display_title(store, &event).as_str().into())],
                    )
                },
            );
        }
    }
    .to_owned()
}

/// A lineup's free-form labels can include scores or game progress.
fn channel_name(store: SportsStore, option: &WatchOption) -> String {
    if store.scores() == Scores::Visible {
        option.name.clone()
    } else {
        let choices = store.choices(&option.event);
        let number = choices.iter().position(|choice| &choice.option == option);
        number.map_or_else(
            || tr("Local feed").to_owned(),
            |index| {
                trf(
                    "Local feed {number}",
                    &[("number", ((index + 1) as u32).into())],
                )
            },
        )
    }
}

fn details_label(
    store: SportsStore,
    key: &iptv_core::sports::EventKey,
    action: &DetailsAction,
) -> String {
    match action {
        DetailsAction::Watch(option) if option.airing.contains(store.now()) => trf(
            "Watch on {channel}",
            &[("channel", channel_name(store, option).as_str().into())],
        ),
        DetailsAction::Watch(_) => tr("Start from beginning").to_owned(),
        DetailsAction::Switch(option) => trf(
            "Switch playlist for {channel}",
            &[("channel", channel_name(store, option).as_str().into())],
        ),
        DetailsAction::Follow(target, state) => {
            let name = match target {
                SportsFollow::League(league) => league_name(league).to_owned(),
                SportsFollow::Team(team) => store
                    .event(key)
                    .and_then(|event| {
                        event
                            .participants
                            .into_iter()
                            .find(|participant| &participant.key == team)
                    })
                    .map(|team| team.name)
                    .unwrap_or_default(),
            };
            let args = &[("name", name.as_str().into())];
            match state {
                FollowState::Following => trf("Follow {name}", args),
                FollowState::Unfollowed => trf("Unfollow {name}", args),
            }
        }
        DetailsAction::Reminder(ReminderEdit::Add(..)) => trf(
            "Remind me {count} minutes before kickoff",
            &[("count", REMINDER_LEAD_MINUTES.into())],
        ),
        DetailsAction::Reminder(ReminderEdit::Cancel(_)) => tr("Cancel reminder").to_owned(),
        DetailsAction::Multiview(option) => trf(
            "Add {channel} live to multiview",
            &[("channel", channel_name(store, option).as_str().into())],
        ),
        DetailsAction::Record(option) => trf(
            "Record now on {channel}",
            &[("channel", channel_name(store, option).as_str().into())],
        ),
        DetailsAction::Dismiss(option) => trf(
            "Wrong game on {channel}",
            &[("channel", channel_name(store, option).as_str().into())],
        ),
        DetailsAction::Guide => tr("Open Live TV guide").to_owned(),
        DetailsAction::AddPlaylist => tr("Add a playlist").to_owned(),
    }
}
