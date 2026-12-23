//! NSH transport only for the Sports Hub mixed-pilot slice.
//! Each open Sports hub binds its renderer frame through a surface-specific mount lease.

use crate::kit::facts::TouchHook;
pub(crate) use crate::screens::sports_view::model::pilot::SportsFrame;
use crate::screens::sports_view::model::{Model, pilot::SportsProjection};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct SportsCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

use super::session::{Panel, Sessions, Stamp};
impl Panel for Model {
    type Projection = SportsProjection;
    type Frame = SportsFrame;
    fn paint(self, frame: &mut Self::Frame) {
        self.paint_frame(frame);
    }
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        SportsFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}
pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<SportsFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
}
fn dispatch(command: SportsCommand) -> bool {
    let SportsCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}
#[module]
pub struct SportsPilot;
#[module]
impl SportsPilot {
    pub fn send(command: SportsCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::sports_view::model::Action;
    use crate::stores::sports::{Hooks, Snapshot, SportsControl, SportsStore};
    use crate::stores::surfaces::SurfacesStore;
    use iptv_core::sports::{Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey};
    use iptv_presentation::sports::GroupKey;
    use nsh_core::element::{Runtime, create_root};
    use std::cell::Cell;
    use std::rc::Rc;

    const NOW: i64 = 1_800_000_000;

    fn interval(start: i64, end: i64) -> Interval {
        Interval::new(NOW + start, NOW + end).expect("generated interval")
    }

    fn event(id: &str, home: &str, away: &str, scores: Option<[u16; 2]>) -> Event {
        Event {
            key: EventKey(id.into()),
            league: LeagueKey("nba".into()),
            participants: vec![
                Team {
                    key: TeamKey(format!("nba:{home}")),
                    name: home.into(),
                    initials: "HM".into(),
                    short_name: None,
                },
                Team {
                    key: TeamKey(format!("nba:{away}")),
                    name: away.into(),
                    initials: "AW".into(),
                    short_name: None,
                },
            ],
            interval: Some(interval(-600, 3_600)),
            status: EventStatus::Live,
            scores,
        }
    }

    fn test_store() -> (SportsStore, SurfacesStore) {
        let surfaces = SurfacesStore::new();
        let store = SportsStore::new(
            Hooks::default(),
            surfaces,
            NOW,
            interval(-3_600, 7_200),
            interval(-3_600, 21_600),
        );
        store.show(false);
        (store, surfaces)
    }

    fn score_toggle_action(frame: &SportsFrame) -> Option<u32> {
        frame
            .controls
            .iter()
            .find(|c| c.id == "sports-scores-toggle")
            .map(|c| c.action)
    }

    #[test]
    fn identical_sports_questions_reject_retired_replies_on_the_same_mount() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::layout::GuideHeader;
        use crate::kit::scale::Scale;
        use crate::screens::sports_view::model::WideChrome;
        use crate::stores::sports::{Choice, PlaybackIntent};
        use iptv_core::{
            live::Identity,
            sports::{WatchOption, WatchStatus},
        };
        use iptv_nav::Action as Key;

        #[component]
        fn Probe() -> impl IntoElement {
            let viewport = crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let plays = Rc::new(Cell::new(None));
            let played = Rc::clone(&plays);
            let saves = Rc::new(Cell::new(0));
            let saved = Rc::clone(&saves);
            let touches = Rc::new(Cell::new(0));
            let touched = Rc::clone(&touches);
            let store = SportsStore::new(
                Hooks {
                    play: Rc::new(move |_, intent, _| played.set(Some(intent))),
                    fixture_consent: Rc::new(move || {
                        saved.set(saved.get() + 1);
                        true
                    }),
                    ..Hooks::default()
                },
                SurfacesStore::new(),
                NOW,
                interval(-3_600, 7_200),
                interval(-3_600, 21_600),
            );
            store.show(false);
            store.configure_fixtures(true, false);
            let game = event("generated-match", "Northport", "Lake City", Some([88, 84]));
            store.publish(Some(Snapshot {
                options: vec![Choice {
                    option: WatchOption {
                        event: game.key.clone(),
                        channel: Identity {
                            source: 1,
                            incarnation: "generated-lineup".into(),
                            channel: "generated-channel".into(),
                        },
                        airing: game.interval.unwrap(),
                        revision: "generated-revision".into(),
                        name: "Generated channel".into(),
                        status: WatchStatus::Confirmed,
                    },
                    source: "Generated lineup".into(),
                    in_schedule: true,
                    start_over: true,
                    plays: 0,
                    number: None,
                    listing: None,
                }],
                events: vec![game.clone()],
                ..Snapshot::default()
            }));
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Keys)),
            );
            let size = Scale::new();
            let model = Model::mount_wide(
                store,
                computed(|| false),
                computed(|| true),
                WideChrome {
                    kit,
                    size,
                    layout: Rc::new(move || GuideHeader::side_by_side(size)),
                    playing: Rc::new(|| false),
                    target: Rc::new(|| None),
                    label: Rc::new(String::new),
                    has_fixture: false,
                    dialog_height: computed(move || Some(size.of(40.0))),
                },
            );
            let frame = bind(
                1,
                model,
                TouchHook::new(move || touched.set(touched.get() + 1)),
            );
            let send = |snapshot: &SportsFrame, action| {
                dispatch(SportsCommand {
                    surface: snapshot.surface,
                    mount: snapshot.mount,
                    version: snapshot.version,
                    action,
                })
            };

            let ask_watch = || {
                assert!(store.focus_event(None, &game.key));
                store.key(Key::Select);
            };
            ask_watch();
            let watch = frame.get_untracked();
            let body = watch.dialog.as_ref().expect("the late-join question");
            assert_eq!(watch.surface, 1);
            assert_eq!(body.title, "Northport – Lake City");
            assert!(body.buttons[1].focused);
            assert!(
                watch.events.is_empty(),
                "a dialog publishes no background events"
            );
            let retired_watch = model.project();
            batch(|| {
                store.back();
                ask_watch();
            });
            let replacement = frame.get_untracked();
            assert_eq!(replacement.mount, watch.mount);
            assert_eq!(replacement.dialog, watch.dialog);
            assert_ne!(replacement.version, watch.version);
            for action in 1..=3 {
                assert!(!send(&watch, action));
                assert!(!retired_watch.resolve(action).unwrap()(model));
            }
            assert_eq!(plays.get(), None);
            assert_eq!(touches.get(), 0);
            assert_eq!(frame.get_untracked().version, replacement.version);
            store.key(Key::MoveLeft);
            let focused = frame.get_untracked();
            assert!(focused.dialog.as_ref().unwrap().buttons[0].focused);
            assert!(!focused.dialog.as_ref().unwrap().buttons[1].focused);
            assert_ne!(
                focused.dialog.as_ref().unwrap().buttons[0].background,
                replacement.dialog.as_ref().unwrap().buttons[0].background
            );
            viewport.set(Size::new(px(1920.0), px(1080.0)));
            let resized = frame.get_untracked();
            let before_size = focused.dialog.as_ref().unwrap();
            let after_size = resized.dialog.as_ref().unwrap();
            assert!(after_size.title_size > before_size.title_size);
            assert!(after_size.button_size > before_size.button_size);
            assert!(after_size.button_height > before_size.button_height);
            assert!(after_size.buttons[0].focused);
            assert_eq!(resized.mount, replacement.mount);
            assert_eq!(
                (focused.version, resized.version),
                (replacement.version, replacement.version),
                "focus and resize must repaint without retiring the same watch question"
            );
            assert!(send(&replacement, 1));
            assert_eq!(plays.get(), Some(PlaybackIntent::StartOver));

            store.explore();
            let consent = frame.get_untracked();
            assert!(consent.dialog.as_ref().unwrap().buttons[0].focused);
            let retired = model.project();
            batch(|| {
                store.back();
                store.explore();
            });
            let replacement = frame.get_untracked();
            assert_eq!(replacement.mount, consent.mount);
            assert_eq!(replacement.dialog, consent.dialog);
            assert_ne!(replacement.version, consent.version);
            for action in 1..=2 {
                assert!(!send(&consent, action));
                assert!(
                    !retired.resolve(action).unwrap()(model),
                    "the owner also rejects it"
                );
            }
            assert_eq!(saves.get(), 0);
            assert_eq!(touches.get(), 1);
            assert_eq!(frame.get_untracked().version, replacement.version);
            store.key(Key::MoveRight);
            let focused = frame.get_untracked();
            assert!(focused.dialog.as_ref().unwrap().buttons[1].focused);
            assert_ne!(
                focused.dialog.as_ref().unwrap().buttons[1].background,
                replacement.dialog.as_ref().unwrap().buttons[1].background
            );
            viewport.set(Size::new(px(1280.0), px(800.0)));
            let resized = frame.get_untracked();
            assert!(
                resized.dialog.as_ref().unwrap().button_height
                    < focused.dialog.as_ref().unwrap().button_height
            );
            assert!(resized.dialog.as_ref().unwrap().buttons[1].focused);
            assert_eq!(resized.mount, replacement.mount);
            assert_eq!(
                (focused.version, resized.version),
                (replacement.version, replacement.version),
                "focus and resize must repaint without retiring the same consent question"
            );
            assert!(send(&replacement, 1));
            assert!(!store.is_open());
            assert_eq!(saves.get(), 0);

            store.explore();
            let current = frame.get_untracked();
            assert!(send(&current, 2));
            assert_eq!(saves.get(), 1);
            assert!(store.fixtures().enabled);
            assert!(frame.get_untracked().dialog.is_none());
            view().child(text("checked Sports dialog replies"))
        }

        let mut config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>());
        config.environment.idiom = nsh_core::platform::Idiom::Desktop;
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:checked Sports dialog replies").unwrap();
    }

    #[test]
    fn removed_group_options_are_rejected_by_the_session_and_live_model() {
        #[component]
        fn Probe() -> impl IntoElement {
            crate::kit::viewport::provide(Size::new(px(650.0), px(1000.0)));
            let (store, _) = test_store();
            let group = GroupKey::League(LeagueKey("nba".into()));
            store.publish(Some(Snapshot {
                events: vec![event("game-alpha", "Northport", "Lake City", None)],
                ..Snapshot::default()
            }));
            let model = Model::mount(store, computed(|| false), computed(|| true));
            bind(0, model, TouchHook::new(|| {}));
            let frame = Sessions::<Model>::frame(0);
            let before = frame.get_untracked();
            assert!(before.agenda);
            let tab = before
                .groups
                .iter()
                .find(|tab| tab.id == "sports-group-league-nba")
                .unwrap();
            let command = || SportsCommand {
                surface: before.surface,
                mount: before.mount,
                version: before.version,
                action: tab.details_action,
            };
            assert_ne!(tab.details_action, 0);
            assert!(dispatch(command()));
            assert_eq!(store.focus().group, group);

            store.publish(Some(Snapshot::default()));
            assert!(!store.navigation().groups.contains(&group));
            let after = frame.get_untracked();
            assert!(
                after
                    .groups
                    .iter()
                    .all(|tab| tab.id != "sports-group-league-nba")
            );
            assert_ne!(before.version, after.version);
            assert!(
                !dispatch(command()),
                "removed group kept its stamped command"
            );
            assert!(
                !model.apply(Action::OpenGroupOptions(group)),
                "the live model reported success for removed group options"
            );

            view().child(text("checked removed sports group"))
        }

        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>()),
        )
        .unwrap();
        app.wait_for("text:checked removed sports group").unwrap();
    }

    #[test]
    fn reactive_updates_score_privacy_stale_navigation_and_replacement_isolation() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let (host, ()) = create_root(|| {
            crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let frame = Sessions::<Model>::frame(0);
            let touches = Rc::new(Cell::new(0u32));
            let touch = {
                let touches = Rc::clone(&touches);
                TouchHook::new(move || touches.set(touches.get() + 1))
            };
            let covered_sig = signal(false);
            let covered = computed(move || covered_sig.get());

            // Mount #1 with a live game whose scores are hidden by default.
            let (first_owner, (first_store, first_surfaces)) = create_root(|| {
                let (store, surfaces) = test_store();
                let snap = Snapshot {
                    events: vec![event(
                        "game-alpha",
                        "Northport",
                        "Lake City",
                        Some([88, 84]),
                    )],
                    ..Snapshot::default()
                };
                store.publish(Some(snap));
                bind(0, Model::mount(store, covered, computed(|| true)), touch);

                (store, surfaces)
            });

            // 1. Score privacy: Scores::Hidden masks scores completely in the projection
            //    (both event rows and focused header time).
            let f1 = frame.get();
            assert!(f1.visible);
            assert!(!f1.scores_visible);
            // Today rows include one entry per participating team row, preserving row identity.
            assert_eq!(f1.events.len(), 2);
            assert_eq!(f1.events[0].title, "Northport vs Lake City");
            assert_eq!(f1.focused_title, "Northport – Lake City");
            assert!(!f1.event_time.contains("88"));
            assert!(!f1.watch_state.is_empty());
            assert!(f1.empty_message.is_empty());
            assert_eq!(
                f1.events[0].score, "",
                "scores must stay masked when Scores::Hidden"
            );
            assert!(
                !f1.events[0].subtitle.contains("88"),
                "subtitle must not leak masked score"
            );

            // Toggle scores via native-gated SportsControl::Scores -> reactive update exposes scores.
            let toggle_action =
                score_toggle_action(&f1).expect("Scores control available on Today");
            assert!(dispatch(SportsCommand {
                surface: f1.surface,
                mount: f1.mount,
                version: f1.version,
                action: toggle_action,
            }));
            let f2 = frame.get();
            assert!(f2.version > f1.version);
            assert!(f2.scores_visible);
            assert_eq!(f2.events[0].score, "88–84");
            assert!(f2.event_time.contains("88–84"));

            // Postponed event must omit score even when Scores::Visible (matches native timeline).
            let mut postponed = event("game-ppd", "Northport", "Lake City", Some([40, 38]));
            postponed.status = EventStatus::Postponed;
            first_store.publish(Some(Snapshot {
                events: vec![postponed],
                ..Snapshot::default()
            }));
            let f_ppd = frame.get();
            assert!(f_ppd.scores_visible);
            assert_eq!(
                f_ppd.events[0].score, "",
                "postponed event must omit score even when Scores::Visible"
            );

            // Empty Following group hides SportsControl::Scores and rejects Action::Control(Scores).
            first_store.select_group(GroupKey::Following);
            let f_following = frame.get();
            assert!(
                score_toggle_action(&f_following).is_none(),
                "empty favorites must not expose Scores toggle"
            );
            assert!(
                !Model::mount(first_store, covered, computed(|| true))
                    .apply(Action::Control(SportsControl::Scores)),
                "Scores toggle must be rejected when not in store.controls()"
            );
            first_store.select_group(GroupKey::Today);

            // Covered overlay hides TSX frame and rejects stale commands BEFORE touch.notify().
            first_store.publish(Some(Snapshot {
                events: vec![event(
                    "game-alpha",
                    "Northport",
                    "Lake City",
                    Some([88, 84]),
                )],
                ..Snapshot::default()
            }));
            let f_before_cover = frame.get();
            let toggle_before_cover = score_toggle_action(&f_before_cover).unwrap();
            let touches_before = touches.get();
            covered_sig.set(true);
            assert!(!frame.get().visible, "covered Sports must hide TSX frame");
            assert!(
                !dispatch(SportsCommand {
                    surface: f_before_cover.surface,
                    mount: f_before_cover.mount,
                    version: f_before_cover.version,
                    action: toggle_before_cover,
                }),
                "command while covered must be rejected"
            );
            assert_eq!(
                touches.get(),
                touches_before,
                "rejected covered command must not invoke touch.notify()"
            );
            assert!(
                !Model::mount(first_store, covered, computed(|| true))
                    .apply(Action::Control(SportsControl::Scores)),
                "direct Model::apply must also reject while covered"
            );
            covered_sig.set(false);
            let f_after_uncover = frame.get();
            assert!(f_after_uncover.visible);
            assert!(f_after_uncover.version > f_before_cover.version);
            assert!(
                !dispatch(SportsCommand {
                    surface: f_before_cover.surface,
                    mount: f_before_cover.mount,
                    version: f_before_cover.version,
                    action: toggle_before_cover,
                }),
                "pre-cover stamp must stay rejected after uncover"
            );

            // Stale control rejection: direct Model::apply rejects controls not in store.controls().
            assert!(
                !Model::mount(first_store, covered, computed(|| true)).apply(Action::Control(
                    SportsControl::Next(EventKey("removed-game".into()))
                )),
                "stale control for removed event must be rejected by Rust policy"
            );

            // Empty snapshot exposes empty_message and clears event list.
            first_store.publish(Some(Snapshot {
                fixture_status: crate::stores::sports::FixtureCoverage::Stale,
                ..Snapshot::default()
            }));
            let f_empty = frame.get();
            assert!(f_empty.events.is_empty());
            assert!(!f_empty.empty_message.is_empty());

            // Restore game-alpha and test real native activation (NOT Next) + details action,
            // preserving row identity when an event appears on multiple team rows.
            first_store.publish(Some(Snapshot {
                events: vec![event(
                    "game-alpha",
                    "Northport",
                    "Lake City",
                    Some([88, 84]),
                )],
                ..Snapshot::default()
            }));
            let f_live = frame.get();
            assert_eq!(f_live.events.len(), 2);
            let initial_row = first_store.focus().row.clone();
            // Activating the second row's entry focuses that distinct row and opens the native
            // game details panel via activate_event -> activate_focused -> show_details (NOT Next).
            assert!(dispatch(SportsCommand {
                surface: f_live.surface,
                mount: f_live.mount,
                version: f_live.version,
                action: f_live.events[1].action,
            }));
            assert_ne!(
                first_store.focus().row,
                initial_row,
                "activating the second row entry must preserve that row's identity"
            );
            assert!(
                first_surfaces.panel_untracked().is_some(),
                "ActivateEvent must execute native watch/details journey, not Next"
            );
            first_surfaces.close_panel();
            assert!(first_surfaces.panel_untracked().is_none());

            // Explicit OpenEventDetails also opens the native details panel.
            let f_details = frame.get();
            assert!(f_details.events[0].details_action > 0);
            assert!(dispatch(SportsCommand {
                surface: f_details.surface,
                mount: f_details.mount,
                version: f_details.version,
                action: f_details.events[0].details_action,
            }));
            assert!(
                first_surfaces.panel_untracked().is_some(),
                "OpenEventDetails must open native game details panel"
            );
            first_surfaces.close_panel();

            // 2. Stale navigation after an event changes:
            // Capture action for game-alpha, then replace snapshot with game-beta.
            let f2 = frame.get();
            let stale_cmd = SportsCommand {
                surface: f2.surface,
                mount: f2.mount,
                version: f2.version,
                action: f2.events[0].action,
            };
            let next_snap = Snapshot {
                events: vec![event("game-beta", "Ridgefield", "Summit", Some([10, 7]))],
                ..Snapshot::default()
            };
            first_store.publish(Some(next_snap));

            let f3 = frame.get();
            assert!(f3.version > f2.version);
            assert_eq!(f3.events[0].title, "Ridgefield vs Summit");
            // Stale transport command from f2 is rejected and never opens game-beta.
            assert!(
                !dispatch(stale_cmd),
                "stale version command must be rejected"
            );
            assert!(first_surfaces.panel_untracked().is_none());
            // Direct stale Model::apply for the removed event is also rejected by Rust policy.
            assert!(
                !Model::mount(first_store, covered, computed(|| true)).apply(
                    Action::ActivateEvent {
                        row: None,
                        key: EventKey("game-alpha".into()),
                    }
                ),
                "removed event must be rejected even on direct Model::apply"
            );
            assert!(first_surfaces.panel_untracked().is_none());

            // 3. Old callbacks cannot affect a replacement mount:
            // Capture a valid command from mount #1, bind #2, then deliver delayed cleanup for #1.
            let old_mount_toggle = SportsCommand {
                surface: f3.surface,
                mount: f3.mount,
                version: f3.version,
                action: score_toggle_action(&f3).unwrap(),
            };
            let old_mount_activate = SportsCommand {
                surface: f3.surface,
                mount: f3.mount,
                version: f3.version,
                action: f3.events[0].action,
            };

            let (second_owner, (_second_store, second_surfaces)) = create_root(|| {
                let (store, surfaces) = test_store();
                let snap = Snapshot {
                    events: vec![event("game-gamma", "Harbor", "Cedar", Some([2, 1]))],
                    ..Snapshot::default()
                };
                store.publish(Some(snap));
                bind(0, Model::mount(store, covered, computed(|| true)), touch);
                (store, surfaces)
            });

            first_owner.dispose();
            let f4 = frame.get();
            assert_eq!(f4.mount, 2);
            assert!(!f4.scores_visible);
            assert_eq!(f4.events[0].title, "Harbor vs Cedar");

            assert!(
                !dispatch(old_mount_toggle),
                "old mount toggle callback must not affect replacement"
            );
            assert!(
                !dispatch(old_mount_activate),
                "old mount activate callback must not affect replacement"
            );
            assert!(!frame.get().scores_visible);
            assert!(second_surfaces.panel_untracked().is_none());

            second_owner.dispose();
        });
        host.dispose();
    }

    #[test]
    fn search_overlay_cover_rejects_stale_toggle_before_touch_and_accepts_fresh_after_uncover() {
        use crate::stores::surfaces::Surface;

        let rt = Runtime::default();
        let _entered = rt.enter();

        let (host, ()) = create_root(|| {
            crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let frame = Sessions::<Model>::frame(0);
            let touches = Rc::new(Cell::new(0u32));
            let touch = {
                let touches = Rc::clone(&touches);
                TouchHook::new(move || touches.set(touches.get() + 1))
            };

            let (owner, (store, surfaces)) = create_root(|| {
                let (store, surfaces) = test_store();
                store.publish(Some(Snapshot {
                    events: vec![event(
                        "game-alpha",
                        "Northport",
                        "Lake City",
                        Some([88, 84]),
                    )],
                    ..Snapshot::default()
                }));
                let covered = computed(move || surfaces.contains(&Surface::Search));
                bind(0, Model::mount(store, covered, computed(|| true)), touch);
                (store, surfaces)
            });

            let f_open = frame.get();
            assert!(f_open.visible);
            assert!(!f_open.scores_visible);
            let stale_toggle = SportsCommand {
                surface: f_open.surface,
                mount: f_open.mount,
                version: f_open.version,
                action: score_toggle_action(&f_open).expect("Scores control available"),
            };

            // Open Search over the retained Sports hub via the real SportsControl::Search action.
            let search_action = f_open
                .controls
                .iter()
                .find(|c| c.id == "sports-control-search")
                .expect("Search control available")
                .action;
            assert!(dispatch(SportsCommand {
                surface: f_open.surface,
                mount: f_open.mount,
                version: f_open.version,
                action: search_action,
            }));
            assert!(surfaces.contains(&Surface::Search));
            assert!(
                store.is_open(),
                "Sports hub stays open under Search overlay"
            );
            assert!(!frame.get().visible, "covered Sports frame must hide");

            // Pre-cover score toggle is rejected while Search covers Sports without touching.
            let touches_while_covered = touches.get();
            assert!(
                !dispatch(SportsCommand {
                    surface: stale_toggle.surface,
                    mount: stale_toggle.mount,
                    version: stale_toggle.version,
                    action: stale_toggle.action,
                }),
                "covered Sports must reject pre-cover score toggle"
            );
            assert_eq!(
                touches.get(),
                touches_while_covered,
                "rejected covered command must not invoke touch.notify()"
            );
            assert!(
                !store
                    .scores(None)
                    .eq(&iptv_presentation::sports::Scores::Visible)
            );

            // Close Search: pre-cover stamp stays rejected, fresh toggle succeeds.
            surfaces.close(&Surface::Search);
            let f_uncovered = frame.get();
            assert!(f_uncovered.visible);
            assert!(f_uncovered.version > f_open.version);
            assert!(
                !dispatch(stale_toggle),
                "pre-cover stamp must stay rejected after uncover"
            );
            assert_eq!(touches.get(), touches_while_covered);

            let fresh_toggle = score_toggle_action(&f_uncovered).expect("Scores control restored");
            assert!(dispatch(SportsCommand {
                surface: f_uncovered.surface,
                mount: f_uncovered.mount,
                version: f_uncovered.version,
                action: fresh_toggle,
            }));
            assert_eq!(touches.get(), touches_while_covered + 1);
            assert!(frame.get().scores_visible);

            owner.dispose();
        });
        host.dispose();
    }
    #[test]
    fn sports_commands_retire_when_chrome_layout_or_slot_changes() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let viewport = crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let (store, _) = test_store();
            store.publish(Some(Snapshot {
                events: vec![event(
                    "game-alpha",
                    "Northport",
                    "Lake City",
                    Some([88, 84]),
                )],
                ..Snapshot::default()
            }));
            let slot_present = signal(true);
            let touches = Rc::new(Cell::new(0u32));
            let touch = {
                let touches = Rc::clone(&touches);
                TouchHook::new(move || touches.set(touches.get() + 1))
            };
            let model = Model::mount(
                store,
                computed(|| false),
                computed(move || slot_present.get()),
            );
            bind(0, model, touch);
            let frame = Sessions::<Model>::frame(0);
            let toggle = |frame: &SportsFrame| SportsCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: score_toggle_action(frame).expect("Scores control available"),
            };

            let wide = frame.get_untracked();
            assert!(wide.visible);
            assert!(!wide.agenda);
            assert!(!wide.scores_visible);

            // Resizing retires the wide actions before JS observes the new layout.
            let agenda = nsh_core::element::batch(|| {
                viewport.set(Size::new(px(800.0), px(1280.0)));
                assert!(!dispatch(toggle(&wide)));
                assert_eq!(touches.get(), 0);
                frame.get_untracked()
            });
            assert!(agenda.visible && agenda.agenda);
            assert_eq!(agenda.mount, wide.mount);
            assert!(agenda.version > wide.version);
            assert!(agenda.events.is_empty());
            assert!(agenda.groups.iter().all(|group| group.details_action != 0));
            assert!(dispatch(toggle(&agenda)));
            assert_eq!(touches.get(), 1);
            let shown = frame.get_untracked();
            assert!(shown.scores_visible);
            assert!(shown.events.is_empty() && shown.event_time.is_empty());

            viewport.set(Size::new(px(1280.0), px(800.0)));
            assert!(!dispatch(toggle(&shown)));
            let restored = frame.get_untracked();
            assert!(restored.visible && !restored.agenda);
            assert!(restored.version > shown.version);
            assert!(!dispatch(toggle(&wide)));
            assert_eq!(touches.get(), 1);

            // Omitting the JS slot retires commands until the chrome is installed again.
            slot_present.set(false);
            assert!(!dispatch(toggle(&restored)));
            assert!(!frame.get_untracked().visible);
            assert_eq!(touches.get(), 1);
            slot_present.set(true);
            let fresh = frame.get_untracked();
            assert!(fresh.visible);
            assert!(fresh.version > restored.version);
            assert!(!dispatch(toggle(&restored)));
            assert!(dispatch(toggle(&fresh)));
            assert_eq!(touches.get(), 2);
            assert!(!frame.get_untracked().scores_visible);
        });
        owner.dispose();
    }

    #[test]
    fn peer_windows_isolate_sports_frames_preserve_privacy_and_survive_peer_reuse() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = create_root(|| {
            let _viewport = crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let live = event("g-live", "Home", "Away", Some([102, 98]));
            let seed = |store: SportsStore| {
                store.publish(Some(Snapshot {
                    events: vec![live.clone()],
                    ..Default::default()
                }));
            };

            let (main_store, _s0) = test_store();
            let (peer_store, _s1) = test_store();
            let (peer_reused_store, _s1b) = test_store();
            seed(main_store);
            seed(peer_store);
            seed(peer_reused_store);

            let (main_owner, main_frame) = create_root(|| {
                let model = Model::mount(main_store, computed(|| false), computed(|| true));
                bind(0, model, TouchHook::new(|| {}))
            });
            let (peer_owner, peer_frame) = create_root(|| {
                let model = Model::mount(peer_store, computed(|| false), computed(|| true));
                bind(1, model, TouchHook::new(|| {}))
            });

            let snap0 = main_frame.get_untracked();
            let snap1 = peer_frame.get_untracked();
            assert!(snap0.visible && snap1.visible);
            assert_eq!(snap0.surface, 0);
            assert_eq!(snap1.surface, 1);
            assert_ne!(snap0.mount, snap1.mount);

            // Privacy: scores default hidden on both main and peer frames.
            assert!(!snap0.scores_visible && !snap1.scores_visible);
            for text in [&snap0.focused_title, &snap1.focused_title] {
                assert!(!text.contains("102") && !text.contains("98"));
            }

            let scores_action = |f: &SportsFrame| score_toggle_action(f).expect("scores control");

            // Negative control: cross-surface stamp mismatch is rejected and leaves both untouched.
            assert!(!dispatch(SportsCommand {
                surface: 1,
                mount: snap0.mount,
                version: snap0.version,
                action: scores_action(&snap0),
            }));
            assert!(!main_frame.get_untracked().scores_visible);
            assert!(!peer_frame.get_untracked().scores_visible);

            // Acting on peer surface 1 updates peer only; main surface 0 stays untouched.
            assert!(dispatch(SportsCommand {
                surface: snap1.surface,
                mount: snap1.mount,
                version: snap1.version,
                action: scores_action(&snap1),
            }));
            assert!(peer_frame.get_untracked().scores_visible);
            assert!(
                !main_frame.get_untracked().scores_visible,
                "untouched main window must keep scores hidden"
            );

            // Peer reuse with overlapping late cleanup on surface 1:
            // mount replacement before disposing retired peer_owner.
            let (reused_owner, reused_frame) = create_root(|| {
                let model = Model::mount(peer_reused_store, computed(|| false), computed(|| true));
                bind(1, model, TouchHook::new(|| {}))
            });
            let snap1_new = reused_frame.get_untracked();
            assert_eq!(snap1_new.surface, 1);
            assert_ne!(snap1_new.mount, snap1.mount);
            assert!(!snap1_new.scores_visible);

            // Disposing retired peer_owner must not clear the reused peer binding
            // or allow retired stamps to act on the replacement.
            peer_owner.dispose();
            assert!(!dispatch(SportsCommand {
                surface: snap1.surface,
                mount: snap1.mount,
                version: snap1.version,
                action: scores_action(&snap1),
            }));
            assert!(!reused_frame.get_untracked().scores_visible);

            // Replacement peer stamp works and still leaves main surface 0 untouched.
            assert!(dispatch(SportsCommand {
                surface: snap1_new.surface,
                mount: snap1_new.mount,
                version: snap1_new.version,
                action: scores_action(&snap1_new),
            }));
            assert!(reused_frame.get_untracked().scores_visible);
            assert!(!main_frame.get_untracked().scores_visible);

            reused_owner.dispose();
            main_owner.dispose();
        });
        root.dispose();
    }

    #[test]
    fn wide_preview_and_rail_actions_preserve_disabled_state_exploring_cover_and_narrow_fallback() {
        let config =
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<WideSportsFixture>());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Wide sports verified").unwrap();
    }

    #[component]
    fn WideSportsFixture() -> impl IntoElement {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
        use crate::kit::layout::GuideHeader;
        use crate::kit::play_signal::ReturnTarget;
        use crate::kit::scale::Scale;
        use crate::screens::sports_view::model::WideChrome;
        use crate::{Input, theme::Theme};
        use iptv_presentation::browse::RailItem;

        let (root, ()) = create_root(|| {
            let viewport = crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
            let kit = Kit::new(
                ThemeFacts::new(signal(Theme::default())),
                InputFacts::new(signal(Input::Pointer)),
            );
            let size = Scale::new();
            let playing = signal(false);
            let playing_target = signal(Some(ReturnTarget::Stream {
                session: 1,
                token: 1,
            }));
            let playing_label = signal("Arena 1".to_owned());
            let covered_sig = signal(false);
            let covered = computed(move || covered_sig.get());
            let returns = Rc::new(Cell::new(0u32));
            let returns_hook = Rc::clone(&returns);
            let destinations = Rc::new(std::cell::RefCell::new(Vec::<RailItem>::new()));
            let dest_hook = Rc::clone(&destinations);
            let touches = Rc::new(Cell::new(0u32));
            let touches_hook = Rc::clone(&touches);

            let surfaces = SurfacesStore::new();
            let hooks = Hooks {
                espn_fixtures: true,
                fixture_consent: Rc::new(|| true),
                fullscreen: Rc::new(move || returns_hook.set(returns_hook.get() + 1)),
                open_destination: Rc::new(move |item| dest_hook.borrow_mut().push(item)),
                rail_items: Rc::new(|| vec![RailItem::Tv, RailItem::Sports, RailItem::Settings]),
                ..Hooks::default()
            };
            let store = SportsStore::new(
                hooks,
                surfaces,
                NOW,
                interval(-3_600, 7_200),
                interval(-3_600, 21_600),
            );
            store.configure_fixtures(true, true);
            store.show(false);

            let (owner, frame) = create_root(|| {
                let model = Model::mount_wide(
                    store,
                    covered,
                    computed(|| true),
                    WideChrome {
                        kit,
                        size,
                        layout: Rc::new(move || GuideHeader::side_by_side(size)),
                        playing: Rc::new(move || playing.get()),
                        target: Rc::new(move || playing_target.get()),
                        label: Rc::new(move || playing_label.get()),
                        has_fixture: false,
                        dialog_height: computed(|| None),
                    },
                );
                bind(
                    0,
                    model,
                    TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
                )
            });

            // 1. Idle preview is disabled (open_action == 0) and rejects ReturnToPlayer.
            let f_idle = frame.get();
            assert!(f_idle.visible);
            assert!(!f_idle.preview.playing);
            assert!(!f_idle.preview.can_open);
            assert_eq!(f_idle.preview.open_action, 0);
            assert!(f_idle.preview.back_shown);
            assert!(f_idle.preview.back_action > 0);
            assert!(f_idle.rail.visible);
            assert_eq!(f_idle.rail.rows.len(), 3);
            assert!(
                f_idle
                    .rail
                    .rows
                    .iter()
                    .any(|r| r.label == "Sports hub" && r.selected)
            );
            let live_action = f_idle
                .rail
                .rows
                .iter()
                .find(|r| r.label == "Live TV")
                .expect("Live TV rail tab")
                .action;
            assert!(dispatch(SportsCommand {
                surface: f_idle.surface,
                mount: f_idle.mount,
                version: f_idle.version,
                action: live_action,
            }));
            assert_eq!(*destinations.borrow(), vec![RailItem::Tv]);
            // Choosing a destination closes the hub; reopen to test playing preview.
            store.show(false);

            // 2. Playing enables preview ReturnToPlayer; swapping the playing channel under
            // generic_caption ("Current preview") preserves caption privacy, bumps version,
            // and rejects stale ReturnToPlayer for the previous channel.
            playing.set(true);
            let f_play = frame.get();
            assert!(f_play.preview.playing);
            assert!(f_play.preview.can_open);
            assert!(f_play.preview.open_action > 0);
            assert_eq!(f_play.preview.caption, "Current preview");
            assert!(dispatch(SportsCommand {
                surface: f_play.surface,
                mount: f_play.mount,
                version: f_play.version,
                action: f_play.preview.open_action,
            }));
            assert_eq!(returns.get(), 1);

            playing_target.set(Some(ReturnTarget::Stream {
                session: 2,
                token: 2,
            }));
            playing_label.set("Arena 2".to_owned());
            let f_swapped = frame.get();
            assert_eq!(f_swapped.preview.caption, "Current preview");
            assert!(
                f_swapped.version > f_play.version,
                "playing channel swap under generic_caption must bump stamp version"
            );
            assert!(
                !dispatch(SportsCommand {
                    surface: f_play.surface,
                    mount: f_play.mount,
                    version: f_play.version,
                    action: f_play.preview.open_action,
                }),
                "stale ReturnToPlayer for Arena 1 must be rejected after swap to Arena 2"
            );
            assert!(dispatch(SportsCommand {
                surface: f_swapped.surface,
                mount: f_swapped.mount,
                version: f_swapped.version,
                action: f_swapped.preview.open_action,
            }));
            assert_eq!(returns.get(), 2);

            // 2b. Same display label across distinct playback streams (e.g. same-named
            // channels across playlists) must still bump version and reject stale ReturnToPlayer.
            playing_label.set("ESPN".to_owned());
            playing_target.set(Some(ReturnTarget::Stream {
                session: 3,
                token: 3,
            }));
            let f_same_label_1 = frame.get();
            playing_target.set(Some(ReturnTarget::Stream {
                session: 4,
                token: 4,
            }));
            let f_same_label_2 = frame.get();
            assert!(
                f_same_label_2.version > f_same_label_1.version,
                "same-label stream swap must bump stamp version"
            );
            assert!(!dispatch(SportsCommand {
                surface: f_same_label_1.surface,
                mount: f_same_label_1.mount,
                version: f_same_label_1.version,
                action: f_same_label_1.preview.open_action,
            }));
            assert!(dispatch(SportsCommand {
                surface: f_same_label_2.surface,
                mount: f_same_label_2.mount,
                version: f_same_label_2.version,
                action: f_same_label_2.preview.open_action,
            }));
            assert_eq!(returns.get(), 3);

            // 2c. Empty display label (VOD / recording / interrupted cast) must still distinguish
            // underlying playback targets and reject stale ReturnToPlayer on target switch.
            playing_label.set(String::new());
            playing_target.set(Some(ReturnTarget::Stream {
                session: 5,
                token: 5,
            }));
            let f_vod_1 = frame.get();
            // Preserves command when no target changes (same session/token, same caption).
            let f_vod_1_again = frame.get();
            assert_eq!(f_vod_1_again.version, f_vod_1.version);
            assert!(dispatch(SportsCommand {
                surface: f_vod_1.surface,
                mount: f_vod_1.mount,
                version: f_vod_1.version,
                action: f_vod_1.preview.open_action,
            }));
            assert_eq!(returns.get(), 4);

            playing_target.set(Some(ReturnTarget::Stream {
                session: 6,
                token: 6,
            }));
            let f_vod_2 = frame.get();
            assert!(
                f_vod_2.version > f_vod_1.version,
                "empty-label VOD stream swap must bump stamp version"
            );
            assert!(!dispatch(SportsCommand {
                surface: f_vod_1.surface,
                mount: f_vod_1.mount,
                version: f_vod_1.version,
                action: f_vod_1.preview.open_action,
            }));

            playing_target.set(Some(ReturnTarget::InterruptedCast));
            let f_cast = frame.get();
            assert!(
                f_cast.version > f_vod_2.version,
                "Stream -> InterruptedCast swap with empty label must bump stamp version"
            );
            assert!(!dispatch(SportsCommand {
                surface: f_vod_2.surface,
                mount: f_vod_2.mount,
                version: f_vod_2.version,
                action: f_vod_2.preview.open_action,
            }));
            assert!(dispatch(SportsCommand {
                surface: f_cast.surface,
                mount: f_cast.mount,
                version: f_cast.version,
                action: f_cast.preview.open_action,
            }));
            assert_eq!(returns.get(), 5);

            // Fail-closed when playing is true but no underlying target exists.
            playing_target.set(None);
            let f_no_target = frame.get();
            assert!(!f_no_target.preview.can_open);
            assert_eq!(f_no_target.preview.open_action, 0);
            assert!(!dispatch(SportsCommand {
                surface: f_cast.surface,
                mount: f_cast.mount,
                version: f_cast.version,
                action: f_cast.preview.open_action,
            }));
            assert_eq!(returns.get(), 5);

            playing_target.set(Some(ReturnTarget::Stream {
                session: 7,
                token: 7,
            }));
            let f_active = frame.get();
            playing.set(false);
            let _ = frame.get();
            assert!(
                !dispatch(SportsCommand {
                    surface: f_active.surface,
                    mount: f_active.mount,
                    version: f_active.version,
                    action: f_active.preview.open_action,
                }),
                "stale ReturnToPlayer after playback stops must be rejected"
            );
            assert_eq!(returns.get(), 5);

            // 3. Focusing the rail hides corner-back and expands rail; stale back is rejected.
            // Moving focus within the expanded rail updates paint WITHOUT bumping stamp version.
            let f_before_rail = frame.get();
            assert!(store.back());
            let f_rail = frame.get();
            assert!(f_rail.rail.expanded);
            assert!(!f_rail.preview.back_shown);
            assert_eq!(f_rail.preview.back_action, 0);
            assert!(
                !dispatch(SportsCommand {
                    surface: f_before_rail.surface,
                    mount: f_before_rail.mount,
                    version: f_before_rail.version,
                    action: f_before_rail.preview.back_action,
                }),
                "stale corner-back command while on Rail must be rejected"
            );
            let settings_idx = f_rail
                .rail
                .rows
                .iter()
                .position(|r| r.label == "Settings")
                .expect("Settings rail tab");
            let settings_bg_before = f_rail.rail.rows[settings_idx].background.clone();
            store.key(iptv_nav::Action::MoveDown);
            let f_rail_moved = frame.get();
            assert_eq!(
                f_rail_moved.version, f_rail.version,
                "focus move within rail must be paint-only and keep command version stable"
            );
            assert_ne!(
                f_rail_moved.rail.rows[settings_idx].background, settings_bg_before,
                "Panel::paint must update focused rail row background"
            );
            assert!(
                dispatch(SportsCommand {
                    surface: f_rail.surface,
                    mount: f_rail.mount,
                    version: f_rail.version,
                    action: f_rail.rail.rows[settings_idx].action,
                }),
                "pre-focus-paint rail command must still dispatch cleanly"
            );
            assert_eq!(
                *destinations.borrow(),
                vec![RailItem::Tv, RailItem::Settings]
            );
            let f_rail = frame.get();

            // 4. Exploring hides the rail and rejects stale rail destination commands.
            let stale_rail = f_rail
                .rail
                .rows
                .iter()
                .find(|r| r.label == "Settings")
                .expect("Settings rail tab")
                .action;
            store.explore();
            let f_explore = frame.get();
            assert!(!f_explore.rail.visible);
            assert!(f_explore.rail.rows.is_empty());
            assert!(f_explore.preview.back_shown);
            assert!(!dispatch(SportsCommand {
                surface: f_rail.surface,
                mount: f_rail.mount,
                version: f_rail.version,
                action: stale_rail,
            }));
            assert_eq!(
                *destinations.borrow(),
                vec![RailItem::Tv, RailItem::Settings]
            );

            // 5. Covering hides frame and rejects commands before touch.notify().
            store.close();
            store.show(false);
            playing.set(true);
            let f_uncovered = frame.get();
            let touches_before = touches.get();
            covered_sig.set(true);
            assert!(!frame.get().visible);
            assert!(!dispatch(SportsCommand {
                surface: f_uncovered.surface,
                mount: f_uncovered.mount,
                version: f_uncovered.version,
                action: f_uncovered.preview.open_action,
            }));
            assert_eq!(touches.get(), touches_before);
            covered_sig.set(false);
            assert!(frame.get().visible);

            // 6. Narrow viewport switches to agenda mode -> wide preview/rail omitted and stale wide commands rejected.
            let f_wide_before_narrow = frame.get();
            viewport.set(Size::new(px(400.0), px(800.0)));
            let f_narrow = frame.get();
            assert!(f_narrow.agenda, "narrow viewport must project agenda mode");
            assert_eq!(f_narrow.preview.open_action, 0);
            assert!(!f_narrow.rail.visible);
            assert!(f_narrow.rail.rows.is_empty());
            assert!(
                !dispatch(SportsCommand {
                    surface: f_wide_before_narrow.surface,
                    mount: f_wide_before_narrow.mount,
                    version: f_wide_before_narrow.version,
                    action: f_wide_before_narrow.preview.open_action,
                }),
                "stale wide ReturnToPlayer must be rejected in narrow agenda mode"
            );

            owner.dispose();
        });
        root.dispose();
        text(|| "Wide sports verified".to_owned())
    }
}
