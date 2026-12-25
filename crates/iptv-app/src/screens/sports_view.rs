//! The Sports destination uses the normal window's video rectangle and guide style.

#[cfg(any(test, not(patina_tsx_hub)))]
mod classic;
mod dialog;
#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_core::sports::leagues::GameNoun;
use iptv_core::sports::{Event, EventStatus, WatchStatus, leagues};
use iptv_presentation::sports::{GroupKey, Scores, shown_status};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{HEADER_TIMES, HEADER_TITLE, LIST_ITEM, MEDIUM, SANS};
use crate::kit::i18n::{tr, trf};
use crate::kit::layout::GuideHeader;
use crate::kit::list_rows::Mark;
use crate::kit::scale::Scale;
use crate::kit::sports_words::{
    StartWording, empty_fixture_window, event_time_for_league, fixture_noun, kickoff_time,
    league_name, loading_fixtures, watch_label,
};
use crate::kit::ui_kit::TOUCH;
use crate::stores::sports::{
    ChannelNotice, FixtureCoverage, GuideCoverage, HubHint, Pane, SportsControl, SportsStore,
};
use crate::theme::{BRIGHT_TEXT, RADIUS, TEXT_SECONDARY_ALPHA};
use crate::tint;

const WHITE: u32 = 0xFFFFFF;

#[derive(Clone)]
pub(crate) struct Preview<L, P, N> {
    pub layout: L,
    pub playing: P,
    pub label: N,
    pub fixture: Option<ImageSrc>,
    #[cfg(feature = "mixed-screens")]
    pub target: Option<std::rc::Rc<dyn Fn() -> Option<crate::kit::play_signal::ReturnTarget>>>,
}

#[cfg(any(not(feature = "mixed-screens"), feature = "test-support"))]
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
    layer_with_chrome(
        store,
        kit,
        touch,
        preview,
        covered,
        #[cfg(feature = "mixed-screens")]
        None,
    )
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct SportsRenderers {
    pub dialogs: Prop<Option<bool>>,
    pub header: Prop<Option<Renderer<model::pilot::SportsFrame>>>,
    pub preview: Prop<Option<Renderer<model::pilot::SportsFrame>>>,
    pub rail: Prop<Option<Renderer<model::pilot::SportsFrame>>>,
}

#[cfg(feature = "mixed-screens")]
impl SportsRenderers {
    fn dialog(self) -> Option<Renderer<model::pilot::SportsFrame>> {
        self.header
            .get()
            .filter(|_| self.dialogs.get() == Some(true))
    }
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
struct MountedRenderers {
    renderers: SportsRenderers,
    #[cfg(any(test, not(patina_tsx_hub)))]
    model: model::Model,
    frame: Memo<model::pilot::SportsFrame>,
    pan: model::Pan,
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    renderers: Option<SportsRenderers>,
    bind: impl Fn(model::Model) -> Memo<model::pilot::SportsFrame> + Copy + 'static,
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
        target,
    } = preview;
    let preview_target = target.unwrap_or_else(|| std::rc::Rc::new(|| None));
    let adjusted_layout = move || {
        let guide = layout();
        if guide.stacked() && !playing() {
            GuideHeader::side_by_side(size)
        } else {
            guide
        }
    };
    let has_fixture = fixture.is_some();
    let mounted = renderers.map(|renderers| {
        let covered_memo = computed(covered);
        let slot_present = computed(move || {
            // Auxiliary slots cannot authorize commands without a full hub.
            if cfg!(all(patina_tsx_hub, not(test))) {
                return !has_fixture
                    && crate::kit::layout::sports_custom()
                    && renderers.header.get().is_some();
            }
            renderers.header.get().is_some()
                || renderers.preview.get().is_some()
                || renderers.rail.get().is_some()
        });
        let model = model::Model::mount_wide(
            store,
            covered_memo,
            slot_present,
            model::WideChrome {
                kit,
                size,
                layout: std::rc::Rc::new(adjusted_layout),
                playing: std::rc::Rc::new(playing),
                target: preview_target,
                label: std::rc::Rc::new(label),
                has_fixture,
                dialog_height: computed(move || {
                    renderers.dialog().is_some().then(|| control_height(size).0)
                }),
            },
        );
        let frame = bind(model);
        MountedRenderers {
            renderers,
            #[cfg(any(test, not(patina_tsx_hub)))]
            model,
            frame,
            pan: model.pan,
        }
    });
    layer_with_chrome(
        store,
        kit,
        touch,
        Preview {
            layout: adjusted_layout,
            playing,
            label,
            fixture,
            target: None,
        },
        covered,
        mounted,
    )
}

fn layer_with_chrome(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    covered: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> impl IntoElement {
    let size = Scale::new();
    let playing = preview.playing;
    let modal = computed(move || matches!(store.pane(), Pane::FixtureConsent(..)));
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
                    #[cfg(any(test, not(patina_tsx_hub)))]
                    {
                        classic::content(
                            store,
                            kit,
                            touch,
                            preview,
                            covered,
                            #[cfg(feature = "mixed-screens")]
                            mounted,
                        )
                    }
                    #[cfg(all(patina_tsx_hub, not(test)))]
                    {
                        mounted.map(|slots| spotlight(store, kit, size, slots))
                    }
                }),
        )
        .child(when(
            move || modal.get(),
            move || {
                dialog::layer(
                    store,
                    kit,
                    touch,
                    size,
                    covered,
                    #[cfg(feature = "mixed-screens")]
                    mounted,
                )
            },
        ))
}

#[cfg(feature = "mixed-screens")]
fn spotlight(store: SportsStore, kit: Kit, size: Scale, slots: MountedRenderers) -> View {
    // Keep the whole hub in one renderer even as video starts, an empty group
    // loads, or an overlay temporarily retires a frame.
    let renderer = slots.renderers.header;
    let keys = computed(move || {
        slots.frame.with(|frame| {
            let at = frame
                .events
                .iter()
                .position(|e| e.active)
                .unwrap_or_default();
            frame
                .events
                .iter()
                .skip(at.saturating_sub(5))
                .take(12)
                .flat_map(|event| event.sides.iter().map(|side| side.identity.clone()))
                .collect::<std::collections::BTreeSet<_>>()
        })
    });
    let pan = move |event: &nsh_core::TouchEvent| {
        // A second finger belongs to the touch that is already down.
        if let [finger] = event.points.as_slice() {
            slots.pan.follow(event.phase, finger.page.x.0);
        }
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .on_touch(pan)
        .child(dynamic(move || {
            let dark = computed(move || {
                let bg = kit.with_theme(|t| t.background.window);
                crate::theme::contrast(bg, 0xFFFFFF) > crate::theme::contrast(bg, 0)
            });
            // Logo subscriptions live only as long as this window's visible teams.
            let logos = keys
                .get()
                .into_iter()
                .map(|id| {
                    let image = store.team_image(iptv_core::sports::TeamKey(id.clone()), dark);
                    (id, image)
                })
                .collect::<std::collections::BTreeMap<_, _>>();
            view().flex_1().min_h(px(0.0)).child(dynamic(move || {
                let render = renderer.get()?;
                let mut frame = slots.frame.get();
                if frame.mount == 0 || !frame.visible || frame.dialog.is_some() {
                    return None;
                }
                for event in &mut frame.events {
                    for side in &mut event.sides {
                        let key = std::mem::take(&mut side.identity);
                        side.badge = logos.get(&key).and_then(|read| read());
                    }
                }
                frame.spotlight = Some(model::pilot::SportsSpotlight::for_window(kit, size));
                Some(render.render(
                    format!("sports-spotlight:{}:{}", frame.surface, frame.mount),
                    frame,
                ))
            }))
        }))
}

fn channel_notice_text(notice: ChannelNotice) -> &'static str {
    match notice {
        ChannelNotice::ListingEnded => tr("The guide listing has ended"),
        ChannelNotice::NoChannel => tr("Not on your channels"),
        ChannelNotice::Possible => watch_label(WatchStatus::Possible),
    }
}

fn hub_event_time(event: &Event, scores: Scores, now: i64) -> String {
    if event.status != EventStatus::Postponed {
        return event_time_for_league(event, scores, now);
    }
    let status = crate::kit::sports_words::postponed_pending();
    let Some(kickoff) = event.interval.map(|range| kickoff_time(range.start())) else {
        return status.to_owned();
    };
    let original = trf("Originally {time}", &[("time", kickoff.as_str().into())]);
    format!("{status}\n{original}")
}

fn header_league_text(header: &crate::stores::sports::HubHeader) -> String {
    header.event.as_ref().map_or_else(
        || tr("Sports").to_owned(),
        |event| league_name(&event.league).to_owned(),
    )
}

fn header_focused_title_text(
    store: SportsStore,
    header: &crate::stores::sports::HubHeader,
) -> String {
    if let Some(event) = header.event.as_ref() {
        display_title(store, event)
    } else if let Some(club) = header.club.as_ref() {
        club.name.clone()
    } else {
        group_label(&store.focus().group)
    }
}

fn header_event_time_text(store: SportsStore, header: &crate::stores::sports::HubHeader) -> String {
    header.event.as_ref().map_or_else(
        || header.absence_line.clone().unwrap_or_default(),
        |event| header_time(event, store.scores(Some(&event.key)), store.now()),
    )
}

fn header_watch_state_text(header: &crate::stores::sports::HubHeader) -> String {
    header.event.as_ref().map_or_else(
        || header.absence_next.clone().unwrap_or_default(),
        |event| {
            if event.status == EventStatus::Postponed {
                return String::new();
            }
            if let Some(replay) = &header.replay_retention {
                return match &header.channel {
                    Some((channel, status)) => format!("{channel} · {replay} · {status}"),
                    None => replay.clone(),
                };
            }
            if header.channel_notice == Some(ChannelNotice::ListingEnded) {
                return channel_notice_text(ChannelNotice::ListingEnded).to_owned();
            }
            if header.candidate_count > 0 {
                return crate::kit::sports_words::candidate_status(header.candidate_count);
            }
            header.channel.as_ref().map_or_else(
                || tr("Not on your channels").to_owned(),
                |(channel, status)| format!("{channel} · {status}"),
            )
        },
    )
}

fn header_ok_hint_text(header: &crate::stores::sports::HubHeader) -> String {
    header
        .hint
        .map_or_else(String::new, |hint| hub_hint_word(hint).to_owned())
}

fn fixture_stale_notice(store: SportsStore) -> String {
    if !store.hub_header().load.empty_favorites
        && store.fixtures().enabled
        && store.snapshot().fixture_status == FixtureCoverage::Stale
    {
        tr("Fixture coverage is incomplete or out of date").to_owned()
    } else {
        String::new()
    }
}

fn hub_hint_word(hint: HubHint) -> &'static str {
    tr(match hint {
        HubHint::Watch | HubHint::FullScreen => "OK: full screen",
        HubHint::Channels => "OK: see the channels",
        HubHint::Reminder => "OK: see the reminder",
        HubHint::ClubOptions => "OK: see club options",
        HubHint::ClubGuide => "Right: guide listing",
        HubHint::WatchCup => "OK to watch this channel now",
        HubHint::Replay => "OK: see the replay",
    })
}

fn header_time(event: &Event, scores: Scores, now: i64) -> String {
    use crate::kit::clock::{date_only, time_only};

    if event.status == EventStatus::Postponed {
        return hub_event_time(event, scores, now);
    }
    let status = match shown_status(event.status, event.interval, now) {
        EventStatus::Scheduled => tr("Upcoming"),
        EventStatus::Live => tr("Live"),
        EventStatus::Final => crate::kit::sports_words::finished_label(Some(&event.league)),
        EventStatus::Postponed => crate::kit::sports_words::postponed_pending(),
        EventStatus::Canceled => tr("Canceled"),
        EventStatus::Unknown => tr("Time to be announced"),
    };
    let mut line = status.to_owned();
    if let Some(start) = event.interval.map(|range| range.start()) {
        let time = time_only(start);
        let start_label = StartWording::for_league(&event.league).header_time(time);
        let date = date_only(start);
        if date != date_only(now) {
            line.push_str(" · ");
            line.push_str(&date);
        }
        line.push_str(" · ");
        line.push_str(&start_label);
    }
    if let Some([first, second]) = scores.for_event(event) {
        line.push_str(&format!(" · {first}–{second}"));
    }
    line
}

fn empty_state_text(store: SportsStore) -> String {
    let load = store.hub_header().load;
    if load.empty_favorites {
        return tr("No favorites yet").to_owned();
    }
    let group = store.focus().group;
    let noun = fixture_noun(match &group {
        GroupKey::League(league) => Some(league),
        _ => None,
    });
    let snapshot = store.snapshot();
    let text = if matches!(store.pane(), Pane::FixtureConsent(..)) {
        tr("Sports schedules and scores are off")
    } else if load.fixtures_failed {
        fixtures_failed(noun)
    } else if store.exploring()
        && store.fixtures().enabled
        && snapshot.fixture_status == FixtureCoverage::Complete
    {
        empty_fixture_window(noun)
    } else if store.exploring()
        && store.fixtures().enabled
        && matches!(
            snapshot.fixture_status,
            FixtureCoverage::Stale | FixtureCoverage::Partial
        )
    {
        tr("Fixture coverage is incomplete or out of date")
    } else if store.exploring() && store.fixtures().enabled {
        if load.reading_guide {
            loading_fixtures(noun)
        } else {
            fixtures_failed(noun)
        }
    } else if load.reading_guide {
        tr("Reading sports airings…")
    } else if load.guide_failed {
        tr("Sports guide coverage is unavailable")
    } else if snapshot.guide == GuideCoverage::Stale {
        tr("Sports guide data may be out of date")
    } else if group == GroupKey::Following {
        tr("Add teams or leagues to Favorites from their options")
    } else if matches!(group, GroupKey::League(league)
        if leagues::Schedule::for_league(&league.0).followed_matchday)
        && snapshot.fixture_status == FixtureCoverage::Complete
    {
        empty_fixture_window(noun)
    } else {
        tr("No sports airings listed on your channels")
    };
    text.to_owned()
}

fn schedule_line_control(
    control: &SportsControl,
    next_schedule: Option<&(iptv_core::sports::LeagueKey, Event)>,
) -> bool {
    matches!(control, SportsControl::Next(key) if next_schedule.is_some_and(|(_, event)| event.key == *key))
}

fn schedule_line_label(league: &iptv_core::sports::LeagueKey, event: &Event) -> Option<String> {
    let date = crate::kit::clock::date_only(event.interval?.start());
    Some(crate::kit::i18n::trf(
        match GameNoun::for_league(&league.0) {
            GameNoun::Game => "Next {league} games {date}.",
            GameNoun::Match => "Next {league} matches {date}.",
        },
        &[
            (
                "league",
                crate::kit::sports_words::league_name(league).into(),
            ),
            ("date", date.as_str().into()),
        ],
    ))
}

fn schedule_line_selected(store: SportsStore, action: &SportsControl) -> bool {
    store.pane() == Pane::Controls(action.clone())
        || (store.pane() == Pane::Grid && store.focus().row.is_none())
}

fn fixtures_failed(noun: GameNoun) -> &'static str {
    tr(match noun {
        GameNoun::Game => "Sports fixtures are unavailable",
        GameNoun::Match => "Matches couldn't be loaded. Your channels still work.",
    })
}

fn control_height(size: Scale) -> Points {
    let height = size.px(40.0);
    if crate::kit::layout::sports_agenda()
        || crate::wiring::device::handheld(crate::wiring::device::host().form_factor)
    {
        height.max(px(TOUCH))
    } else {
        height
    }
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
        .min_h(move || control_height(size))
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
        SportsControl::Search if store.hub_header().load.empty_favorites => {
            tr("Find a team or league")
        }
        SportsControl::Search => tr("Search"),
        SportsControl::Scores if store.scores(None) == Scores::Visible => tr("Hide scores"),
        SportsControl::Scores => tr("Show scores"),
        SportsControl::AddPlaylist => tr("Add a playlist"),
        SportsControl::Settings => tr("Settings"),
        SportsControl::Refresh => {
            let load = store.hub_header().load;
            if load.guide_failed || load.fixtures_failed {
                tr("Try again")
            } else if store.exploring() {
                tr("Update fixtures")
            } else {
                tr("Update guide")
            }
        }
        SportsControl::Next(key) => tr(
            match fixture_noun(store.event(key).as_ref().map(|event| &event.league)) {
                GameNoun::Game => "Next game",
                GameNoun::Match => "Next match",
            },
        ),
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
    fn hub_header_and_event_time_use_localized_finished_status() {
        use crate::kit::i18n::in_language;
        use iptv_core::sports::EventKey;

        let mut event = Event {
            key: EventKey("generated-final".into()),
            league: LeagueKey("nba".into()),
            participants: Vec::new(),
            interval: None,
            status: EventStatus::Final,
            scores: Some([3, 1]),
        };
        for (language, league, finish, unknown) in [
            ("en", "nba", "Final", "Time to be announced"),
            ("en", "premier-league", "Full time", "Time to be announced"),
            ("fr", "nba", "Terminé", "Horaire à confirmer"),
            (
                "fr",
                "premier-league",
                "Fin du match",
                "Horaire à confirmer",
            ),
        ] {
            event.league = LeagueKey(league.into());
            in_language(language, || {
                assert_eq!(header_time(&event, Scores::Hidden, 0), finish);
                // Agenda and timeline use the same status and score masking.
                assert_eq!(
                    hub_event_time(&event, Scores::Hidden, 0),
                    format!("{finish} · {unknown}")
                );
            });
        }
    }

    #[test]
    fn fixture_loading_and_empty_copy_uses_the_league_noun() {
        use crate::kit::i18n::in_language;

        for (language, league, loading, failed, empty) in [
            (
                "en",
                "nfl",
                "Loading sports fixtures…",
                "Sports fixtures are unavailable",
                "No games scheduled in this window",
            ),
            (
                "en",
                "premier-league",
                "Loading matches…",
                "Matches couldn't be loaded. Your channels still work.",
                "No matches scheduled in this window",
            ),
            (
                "fr",
                "nfl",
                "Chargement du calendrier sportif…",
                "Le calendrier sportif est indisponible",
                "Aucun match prévu sur cette période",
            ),
            (
                "fr",
                "premier-league",
                "Chargement des matchs…",
                "Impossible de charger les matchs. Vos chaînes restent disponibles.",
                "Aucun match prévu sur cette période",
            ),
        ] {
            let noun = fixture_noun(Some(&LeagueKey(league.into())));
            in_language(language, || {
                assert_eq!(loading_fixtures(noun), loading);
                assert_eq!(fixtures_failed(noun), failed);
                assert_eq!(empty_fixture_window(noun), empty);
            });
        }
    }

    #[test]
    fn wide_timeline_stays_visible_when_the_only_row_is_a_bye() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, ()) = create_root(|| {
            let window = Interval::new(0, 7_200).unwrap();
            let store = SportsStore::new(
                Hooks::default(),
                crate::stores::surfaces::SurfacesStore::new(),
                3_600,
                window,
                window,
            );
            assert!(!classic::has_timeline_content(store));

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
            assert!(classic::has_timeline_content(store));
        });
        owner.dispose();
    }

    #[test]
    fn a_game_with_no_report_is_headed_live_during_its_slot() {
        use crate::kit::i18n::in_language;
        use iptv_core::sports::{Event, EventKey, EventStatus, LeagueKey};

        let mut event = Event {
            key: EventKey("generated-unreported".into()),
            league: LeagueKey("generated-league".into()),
            participants: Vec::new(),
            interval: iptv_core::sports::Interval::new(1_000, 4_600),
            status: EventStatus::Scheduled,
            scores: None,
        };
        in_language("en", || {
            for status in [EventStatus::Scheduled, EventStatus::Unknown] {
                event.status = status;
                let said = header_time(&event, Scores::Hidden, 2_000);
                assert!(said.starts_with("Live"), "{said}");
            }
        });
    }
}
