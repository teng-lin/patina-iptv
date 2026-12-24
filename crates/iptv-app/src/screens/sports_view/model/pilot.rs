//! Versioned display projection for the Sports Hub mixed-pilot slice.
//! Keep event/group keys private in Rust; mask scores unless `Scores::Visible`
//! and never expose postponed scores.

use iptv_core::sports::{Event, EventStatus};
use iptv_presentation::browse::RailItem;
use iptv_presentation::sports::{GroupKey, Scores};
use nsh_core::{element::ImageSrc, prelude::*};

use super::{Action, Model};
use crate::kit::fonts::{HEADER_TIMES, HEADER_TITLE, LIST_ITEM, SANS};
use crate::kit::i18n::tr;
use crate::kit::layout::{PREVIEW_MARGIN, SportsGeometry};
use crate::kit::list_rows::Mark;
use crate::kit::navigation_rail as nav_rail;
use crate::kit::play_signal::ReturnTarget;
use crate::kit::ui_kit::{self, DialogButton, DialogFrame, TOUCH};
use crate::stores::sports::{HubHint, Pane, SportsControl, SportsStore};
use crate::theme::{BRIGHT_TEXT, FOCUSED_CELL, RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SportsPreview {
    pub width: f32,
    pub height: f32,
    pub playing: bool,
    pub can_open: bool,
    pub open_label: String,
    pub open_action: u32,
    pub idle_label: String,
    pub idle_background: String,
    pub caption: String,
    pub caption_font_family: String,
    pub caption_font_size: f32,
    pub caption_pad_x: f32,
    pub caption_pad_y: f32,
    pub back_shown: bool,
    pub back_label: String,
    pub back_action: u32,
    pub back_background: String,
    pub back_icon: ImageSrc,
    pub back_left: f32,
    pub back_top: f32,
    pub back_size: f32,
}

impl Default for SportsPreview {
    fn default() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            playing: false,
            can_open: false,
            open_label: String::new(),
            open_action: 0,
            idle_label: String::new(),
            idle_background: String::new(),
            caption: String::new(),
            caption_font_family: String::new(),
            caption_font_size: 0.0,
            caption_pad_x: 0.0,
            caption_pad_y: 0.0,
            back_shown: false,
            back_label: String::new(),
            back_action: 0,
            back_background: String::new(),
            back_icon: ImageSrc::svg_markup(""),
            back_left: 0.0,
            back_top: 0.0,
            back_size: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SportsRailItem {
    pub action: u32,
    pub label: String,
    pub icon: ImageSrc,
    pub bottom: bool,
    pub selected: bool,
    pub focused: bool,
    pub color: String,
    pub background: String,
    pub height: f32,
    pub side_margin: f32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsRail {
    pub visible: bool,
    pub expanded: bool,
    pub width: f32,
    pub background: String,
    pub gap: f32,
    pub margin: f32,
    pub padding: f32,
    pub radius: f32,
    pub icon_size: f32,
    pub text_size: f32,
    pub font_family: String,
    pub rows: Vec<SportsRailItem>,
}

fn css(color: Rgba) -> String {
    format!("#{:08X}", u32::from(color))
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsSide {
    pub name: String,
    pub initials: String,
    pub badge: Option<ImageSrc>,
    pub identity: String,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsItem {
    pub sides: Vec<SportsSide>,
    pub followed: bool,
    pub feed_count: u32,
    pub starts_in: Option<f32>,
    pub ends_in: Option<f32>,
    pub start_label: String,
    pub slot_row: u32,
    pub slot_col: u32,
    pub focus_action: u32,
    pub live: bool,
    pub competition: String,
    pub phase: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub score: String,
    pub active: bool,
    pub is_switch: bool,
    pub checked: bool,
    pub action: u32,
    pub details_action: u32,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SportsScheduleLine {
    pub label: String,
    pub action: u32,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SportsBodyStyle {
    pub scale: f32,
    pub title_size: f32,
    pub control_size: f32,
    pub control_height: f32,
    pub font_family: String,
    pub control_background: String,
    pub control_color: String,
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct SportsSpotlight {
    pub columns: u32,
    pub matchday: bool,
    pub timeline: bool,
    pub board: String,
    pub inset: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub accent: String,
    pub main: String,
    pub window: String,
    pub panel: String,
    pub alt: String,
    pub font_family: String,
}

impl SportsSpotlight {
    /// Capture geometry in the rendering surface's owner, outside shared session projection.
    pub(crate) fn for_window(kit: crate::kit::facts::Kit, size: crate::kit::scale::Scale) -> Self {
        let viewport = crate::kit::viewport::size();
        let geometry = crate::kit::layout::sports_geometry();
        kit.with_theme(|theme| Self {
            columns: crate::kit::layout::sports_columns() as u32,
            matchday: crate::kit::layout::sports_drawer(),
            timeline: geometry == Some(SportsGeometry::Lanes),
            board: geometry.map_or("", SportsGeometry::board).to_owned(),
            inset: PREVIEW_MARGIN,
            width: viewport.width.0,
            height: viewport.height.0 - safe_area().top.0 - safe_area().bottom.0,
            scale: size.get(),
            accent: css(rgb(theme.accent.light)),
            main: css(rgb(theme.accent.main)),
            window: css(rgb(theme.background.window)),
            panel: css(rgb(theme.background.panel)),
            alt: css(rgb(theme.background.alt)),
            font_family: SANS.to_owned(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SportsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub agenda: bool,
    pub title: String,
    pub league: String,
    pub focused_title: String,
    pub event_time: String,
    pub watch_state: String,
    pub ok_hint: String,
    pub fixture_status: String,
    pub empty_message: String,
    pub next_schedule: Option<SportsScheduleLine>,
    /// Set only when the existing Sports renderer is placed above the native grid.
    pub body_style: Option<SportsBodyStyle>,
    pub spotlight: Option<SportsSpotlight>,
    pub tabs_focused: bool,
    pub cards_focused: bool,
    pub hour_labels: Vec<String>,
    pub scores_visible: bool,
    pub back: u32,
    pub home: u32,
    pub preview: SportsPreview,
    pub rail: SportsRail,
    pub groups: Vec<SportsItem>,
    pub controls: Vec<SportsItem>,
    pub events: Vec<SportsItem>,
    pub dialog: Option<DialogFrame>,
    pub dialog_watch: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct SportsProjection {
    pub(crate) frame: SportsFrame,
    actions: Vec<Action>,
    preview_target: Option<ReturnTarget>,
    replay_shielded: bool,
}

impl SportsProjection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

fn event_title(event: &Event) -> String {
    if event.participants.len() >= 2 {
        format!(
            "{} vs {}",
            event.participants[0].name, event.participants[1].name
        )
    } else if let Some(first) = event.participants.first() {
        first.name.clone()
    } else {
        event.key.0.clone()
    }
}

fn masked_score(event: &Event, scores: Scores) -> String {
    if event.status == EventStatus::Postponed {
        return String::new();
    }
    match scores.for_event(event) {
        Some([a, b]) => format!("{a}–{b}"),
        None => String::new(),
    }
}

fn control_id(control: &SportsControl) -> &'static str {
    match control {
        SportsControl::Now => "sports-control-now",
        SportsControl::Search => "sports-control-search",
        SportsControl::Scores => "sports-scores-toggle",
        SportsControl::AddPlaylist => "sports-control-add-playlist",
        SportsControl::Settings => "sports-control-settings",
        SportsControl::Refresh => "sports-control-refresh",
        SportsControl::Next(_) => "sports-control-next",
    }
}

fn group_id(group: &GroupKey) -> String {
    match group {
        GroupKey::Today => "sports-group-today".to_owned(),
        GroupKey::Following => "sports-group-following".to_owned(),
        GroupKey::League(key) => format!("sports-group-league-{}", key.0),
        GroupKey::Edition(edition) => format!("sports-group-edition-{edition}"),
    }
}

impl Model {
    pub(crate) fn project(self) -> SportsProjection {
        let store = self.store;
        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("sports action count fits in u32")
        };
        if let Some(prompt) = super::super::dialog::Prompt::read(store) {
            let watch = prompt.watch();
            let buttons = (0..if watch { 3 } else { 2 })
                .map(|index| {
                    register(Action::Dialog(prompt.question.clone(), index));
                    DialogButton {
                        label: prompt.label(store, index),
                        ..Default::default()
                    }
                })
                .collect();
            return SportsProjection {
                frame: SportsFrame {
                    dialog_watch: watch,
                    dialog: Some(DialogFrame {
                        body: prompt.message().to_owned(),
                        title: prompt.title,
                        buttons,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                actions,
                ..Default::default()
            };
        }

        let focus = store.focus();
        let agenda = self.agenda.get();
        let global_scores = store.scores(None);
        let scores_visible = global_scores == Scores::Visible;

        let back = register(Action::Back);

        use crate::stores::sports::SpotlightTime;
        let navigation = store.navigation();
        let current = navigation.time;
        let groups = navigation
            .tabs
            .into_iter()
            .map(|(group, time)| {
                let active = focus.group == group && time == current;
                if time != SpotlightTime::Today {
                    let (id, label) = if time == SpotlightTime::Live {
                        ("sports-group-live", tr("Live"))
                    } else {
                        ("sports-group-upcoming", tr("Upcoming"))
                    };
                    return SportsItem {
                        id: id.into(),
                        title: label.into(),
                        active,
                        action: register(Action::SelectTime(time)),
                        ..Default::default()
                    };
                }
                let id = group_id(&group);
                let title = super::super::group_label(&group);
                let details_action = if agenda || crate::kit::layout::sports_custom() {
                    register(Action::OpenGroupOptions(group.clone()))
                } else {
                    0
                };
                let action = register(Action::SelectGroup(group));
                SportsItem {
                    id,
                    title,
                    subtitle: String::new(),
                    score: String::new(),
                    active,
                    is_switch: false,
                    checked: false,
                    action,
                    details_action,
                    ..Default::default()
                }
            })
            .collect();

        let header = store.hub_header();
        let pane = store.pane();
        let controls = store
            .controls()
            .into_iter()
            .filter(|control| {
                !super::super::schedule_line_control(control, header.next_schedule.as_ref())
            })
            .map(|control| {
                let id = control_id(&control).to_owned();
                let title = super::super::control_label(&control, store);
                let active = pane == Pane::Controls(control.clone());
                let is_switch = matches!(control, SportsControl::Scores);
                let checked = is_switch && scores_visible;
                let action = register(Action::Control(control));
                SportsItem {
                    id,
                    title,
                    subtitle: String::new(),
                    score: String::new(),
                    active,
                    is_switch,
                    checked,
                    action,
                    details_action: 0,
                    ..Default::default()
                }
            })
            .collect();

        let next_schedule = header.next_schedule.as_ref().and_then(|(league, event)| {
            let label = super::super::schedule_line_label(league, event)?;
            let control = SportsControl::Next(event.key.clone());
            Some(SportsScheduleLine {
                label,
                action: register(Action::Control(control)),
                selected: false,
            })
        });

        let mut frame = SportsFrame {
            visible: true,
            agenda,
            title: match current {
                SpotlightTime::Today => super::super::group_label(&focus.group),
                SpotlightTime::Live => tr("Live").into(),
                SpotlightTime::Upcoming => tr("Upcoming").into(),
            },
            next_schedule,
            scores_visible,
            back,
            home: if navigation.can_open_home {
                register(Action::Home)
            } else {
                0
            },
            groups,
            controls,
            ..SportsFrame::default()
        };
        if agenda {
            // The virtualized native agenda reads events directly from the store.
            return SportsProjection {
                frame,
                actions,
                preview_target: None,
                replay_shielded: false,
            };
        }

        let now = store.now();
        let geometry = crate::kit::layout::sports_geometry();
        let board = geometry.is_some_and(|geometry| !geometry.board().is_empty());
        let followed = board.then(|| {
            store
                .group_events(&GroupKey::Following)
                .into_iter()
                .map(|event| event.key)
                .collect::<std::collections::BTreeSet<_>>()
        });
        if geometry == Some(SportsGeometry::List) {
            frame.hour_labels = (0..=4)
                .map(|hour| crate::kit::clock::time_only(now.saturating_add(hour * 3600)))
                .collect();
        }
        let group_events = store.group_events(&focus.group);
        let absences = store.absences(&focus.group);
        let mut replay_shielded = false;
        let mut events = Vec::new();
        let rows = store.rows(&group_events, &absences);
        let games = if geometry.is_some() {
            SportsStore::unique_games(&rows, now)
                .into_iter()
                .enumerate()
                .map(|(i, (row, event))| (0, i, row, event))
                .collect::<Vec<_>>()
        } else {
            rows.iter()
                .enumerate()
                .flat_map(|(i, row)| {
                    row.events
                        .iter()
                        .enumerate()
                        .map(move |(j, &game)| (i, j, row, game))
                })
                .collect()
        };
        let cells = geometry.map(|geometry| {
            geometry.cells(
                games.iter().map(|(_, _, _, e)| *e),
                now,
                crate::kit::layout::sports_columns(),
            )
        });
        for (row_index, event_index, row, event) in games {
            let scores = store.scores(Some(&event.key));
            if scores != global_scores {
                replay_shielded = true;
            }
            let active = focus.event.as_ref() == Some(&event.key)
                && (geometry.is_some()
                    || focus.row.is_none()
                    || focus.row.as_ref() == Some(&row.key));
            let title = event_title(event);
            let subtitle = super::super::hub_event_time(event, scores, now);
            let score = masked_score(event, scores);
            let action = register(Action::ActivateEvent {
                row: Some(row.key.clone()),
                key: event.key.clone(),
            });
            let details_action = register(Action::OpenEventDetails {
                row: Some(row.key.clone()),
                key: event.key.clone(),
            });
            let mut item = SportsItem {
                id: format!("sports-event-{row_index}-{event_index}"),
                title,
                subtitle,
                score,
                active,
                is_switch: false,
                checked: false,
                action,
                details_action,
                ..Default::default()
            };
            if let Some(cells) = &cells {
                let (row_cell, column_cell) = cells[event_index];
                item.slot_row = row_cell as u32;
                item.slot_col = column_cell as u32;
                item.focus_action = register(Action::FocusEvent {
                    row: row.key.clone(),
                    key: event.key.clone(),
                });
                item.live = iptv_presentation::sports::live_now(event.status, event.interval, now);
                if let Some(followed) = &followed {
                    item.followed = followed.contains(&event.key);
                    if item.live {
                        item.feed_count = store.lineup(&event.key, now).len() as u32;
                    }
                    if let Some(interval) = event.interval {
                        item.starts_in = Some(interval.start().saturating_sub(now) as f32 / 60.);
                        item.ends_in = Some(interval.end().saturating_sub(now) as f32 / 60.);
                        item.start_label = crate::kit::clock::time_only(interval.start());
                    }
                }
                item.competition = super::super::league_name(&event.league).to_owned();
                item.phase = super::super::hub_event_time(event, Scores::Hidden, now);
                if event.participants.len() != 2 {
                    item.title = if event.participants.is_empty() {
                        item.competition.clone()
                    } else {
                        event
                            .participants
                            .iter()
                            .map(|p| p.name.as_str())
                            .collect::<Vec<_>>()
                            .join(" · ")
                    };
                    item.score.clear();
                } else {
                    item.sides = event
                        .participants
                        .iter()
                        .take(2)
                        .map(|team| SportsSide {
                            name: team.name.clone(),
                            initials: team.initials.clone(),
                            identity: team.key.0.clone(),
                            badge: None,
                        })
                        .collect();
                }
            }
            events.push(item);
        }

        if group_events.is_empty() && absences.is_empty() && header.next_schedule.is_none() {
            frame.empty_message = super::super::empty_state_text(store);
        }
        if geometry.is_some() && events.is_empty() && current != SpotlightTime::Today {
            frame.empty_message = tr("No games scheduled in this window").into();
        }
        frame.events = events;
        frame.league = super::super::header_league_text(&header);
        frame.focused_title = super::super::header_focused_title_text(store, &header);
        frame.event_time = super::super::header_event_time_text(store, &header);
        frame.watch_state = super::super::header_watch_state_text(&header);
        frame.tabs_focused = pane == Pane::Groups;
        frame.cards_focused = pane == Pane::Grid;
        frame.ok_hint = if geometry.is_some() {
            match header.hint {
                Some(HubHint::Preview) => tr("Watch live").to_owned(),
                Some(HubHint::FullScreen) => tr("Full screen").to_owned(),
                Some(HubHint::WatchOrReplay) => super::super::header_ok_hint_text(&header),
                _ if header
                    .event
                    .as_ref()
                    .is_some_and(|e| store.lineup(&e.key, now).is_empty()) =>
                {
                    tr("Find channels").into()
                }
                _ => tr("Watch live").into(),
            }
        } else {
            super::super::header_ok_hint_text(&header)
        };
        frame.fixture_status = super::super::fixture_stale_notice(store);

        let mut preview_target = None;
        let (preview, rail) = self
            .wide
            .and_then(|wide| {
                wide.try_with(|chrome| {
                    let layout = (chrome.layout)();
                    let playing = (chrome.playing)();
                    let target = if playing && !chrome.has_fixture {
                        (chrome.target)()
                    } else {
                        None
                    };
                    let can_open = target.is_some();
                    preview_target = target;
                    let open_action =
                        target.map_or(0, |target| register(Action::ReturnToPlayer(target)));
                    let live_label = if playing {
                        (chrome.label)()
                    } else {
                        String::new()
                    };
                    let caption = if !playing {
                        String::new()
                    } else if crate::kit::layout::sports_drawer() {
                        live_label
                    } else if !chrome.has_fixture && header.hint == Some(HubHint::FullScreen) {
                        tr(if ui_kit::touch_surface() {
                            "Current preview"
                        } else {
                            "Preview · OK for full screen"
                        })
                        .to_owned()
                    } else if !chrome.has_fixture && header.generic_caption {
                        tr("Current preview").to_owned()
                    } else {
                        live_label
                    };
                    let rail_expanded = matches!(pane, Pane::Rail(_));
                    let drawer = crate::kit::layout::sports_drawer();
                    let back_shown = (store.exploring() || !rail_expanded)
                        && (!drawer || chrome.kit.back_controls());
                    let inset = safe_area();
                    let back_action = if back_shown {
                        register(Action::Back)
                    } else {
                        0
                    };
                    let back_icon = ui_kit::back_chevron();
                    let preview = SportsPreview {
                        width: layout.preview.0,
                        height: layout.preview.1,
                        playing,
                        can_open,
                        open_label: tr("Back to the player").to_owned(),
                        open_action,
                        idle_label: tr("Nothing playing").to_owned(),
                        idle_background: css(rgb(chrome.kit.with_theme(|t| t.guide().cell))),
                        caption,
                        caption_font_family: crate::kit::fonts::SANS.to_owned(),
                        caption_font_size: chrome.size.text_px(LIST_ITEM).0,
                        caption_pad_x: chrome.size.of(10.0),
                        caption_pad_y: chrome.size.of(4.0),
                        back_shown,
                        back_label: if !drawer || navigation.back_leaves_layer {
                            tr("Back")
                        } else if pane == Pane::Groups {
                            tr("Menu")
                        } else {
                            tr("Groups")
                        }
                        .to_owned(),
                        back_action,
                        back_background: css(tint(
                            chrome.kit.with_theme(|t| t.background.panel),
                            0xE0,
                        )),
                        back_icon,
                        back_left: ui_kit::corner_back_left(inset.left.0, layout.preview.0)
                            - PREVIEW_MARGIN,
                        back_top: 16.0 - PREVIEW_MARGIN,
                        back_size: TOUCH,
                    };

                    let rail_visible = !store.exploring();
                    let items = navigation.rail_items;
                    let available = crate::kit::viewport::size().height.0
                        - layout.height
                        - inset.top.0
                        - inset.bottom.0
                        - 16.0;
                    let base_height = nav_rail::item_height_for(available, items.len());
                    let rows = if rail_visible {
                        items
                            .into_iter()
                            .map(|item| {
                                let selected = item == RailItem::Sports;
                                let touch_sports = nav_rail::touch_sports(item, rail_expanded);
                                let action = register(Action::ChooseDestination(item));
                                SportsRailItem {
                                    action,
                                    label: nav_rail::label(item).to_owned(),
                                    icon: nav_rail::icon(item),
                                    bottom: item.at_bottom(),
                                    selected,
                                    focused: false,
                                    color: css(nav_rail::item_color(chrome.kit, false, selected)),
                                    background: css(rgba(0)),
                                    height: nav_rail::button_height(base_height, touch_sports),
                                    side_margin: nav_rail::side_margin(touch_sports),
                                }
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let rail = SportsRail {
                        visible: rail_visible,
                        expanded: rail_expanded,
                        width: if rail_expanded {
                            nav_rail::RAIL_W
                                + (nav_rail::RAIL_OPEN_W - nav_rail::RAIL_W) * chrome.size.get()
                        } else {
                            nav_rail::RAIL_W
                        },
                        background: css(rgb(chrome.kit.with_theme(|t| t.background.panel))),
                        gap: chrome.size.of(nav_rail::ITEM_GAP),
                        margin: nav_rail::ITEM_MARGIN,
                        padding: nav_rail::ITEM_PADDING,
                        radius: RADIUS,
                        icon_size: base_height.min(nav_rail::ICON),
                        text_size: nav_rail::text_size(chrome.size, base_height).0,
                        font_family: crate::kit::fonts::SANS.to_owned(),
                        rows,
                    };
                    (preview, rail)
                })
            })
            .unwrap_or_default();
        frame.preview = preview;
        frame.rail = rail;
        SportsProjection {
            frame,
            actions,
            preview_target,
            replay_shielded,
        }
    }

    pub(crate) fn paint_frame(self, frame: &mut SportsFrame) {
        if let Some(dialog) = &mut frame.dialog {
            let focused = match self.store.pane() {
                Pane::StartOver(_, index, ..) | Pane::FixtureConsent(_, index) => index,
                _ => return,
            };
            let (size, button_height) = self
                .wide
                .expect("a Sports dialog uses the window renderer")
                .with(|wide| (wide.size, wide.dialog_height.get().unwrap_or_default()));
            // Focus and sizing change the display, not the question or its answers.
            dialog.font_family = SANS.to_owned();
            dialog.title_size = size.text_px(HEADER_TITLE).0;
            dialog.title_color = css(rgb(BRIGHT_TEXT));
            dialog.title_medium = true;
            dialog.body_size = size.text_px(HEADER_TIMES).0;
            dialog.body_color = css(tint(super::super::WHITE, TEXT_SECONDARY_ALPHA));
            dialog.button_size = size.text_px(LIST_ITEM).0;
            dialog.button_height = button_height;
            dialog.button_padding = size.of(12.0);
            dialog.button_radius = RADIUS;
            dialog.gap = size.of(if frame.dialog_watch { 8.0 } else { 10.0 });
            dialog.action_gap = size.of(8.0);
            for (index, button) in dialog.buttons.iter_mut().enumerate() {
                button.focused = focused == index;
                let mark = Mark::of(button.focused, true);
                button.background = css(mark.bg());
                button.color = css(mark.text());
            }
            return;
        }

        if let Some(line) = frame.next_schedule.as_mut()
            && let Some((_, event)) = self.store.hub_header().next_schedule
        {
            line.selected =
                super::super::schedule_line_selected(self.store, &SportsControl::Next(event.key));
        }

        let Some(kit) = self.wide.and_then(|w| w.try_with(|c| c.kit)) else {
            return;
        };
        if !frame.rail.visible || frame.rail.rows.is_empty() {
            return;
        }
        let Pane::Rail(focused_item) = self.store.pane() else {
            return;
        };
        let focused_label = nav_rail::label(focused_item);
        for row in &mut frame.rail.rows {
            if row.label == focused_label {
                row.focused = true;
                row.color = css(nav_rail::item_color(kit, true, row.selected));
                row.background = css(rgb(FOCUSED_CELL));
            }
        }
    }
}
