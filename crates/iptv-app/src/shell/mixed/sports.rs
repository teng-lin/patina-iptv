//! NSH transport only for the Sports Hub mixed-pilot slice.
//! One slot per supported surface, one mount lease per opening.

use crate::kit::facts::TouchHook;
use crate::screens::sports_view::model::{
    Model,
    pilot::{SportsFrame, SportsProjection},
};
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
pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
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
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<SportsFrame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: SportsCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::sports_view::model::Action;
    use crate::stores::sports::{Hooks, Snapshot, SportsStore};
    use crate::stores::surfaces::SurfacesStore;
    use iptv_core::sports::{Event, EventKey, EventStatus, Interval, LeagueKey, Team, TeamKey};
    use nsh_core::element::{Runtime, create_root};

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

    #[test]
    fn reactive_updates_score_privacy_stale_navigation_and_replacement_isolation() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let (host, ()) = create_root(|| {
            let frame = Sessions::<Model>::frame(0);
            let touch = TouchHook::new(|| {});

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
                bind(0, Model::mount(store), touch);

                (store, surfaces)
            });

            // 1. Score privacy: Scores::Hidden masks scores completely in the projection
            //    (both event rows and focused header time).
            let f1 = frame.get();
            assert!(f1.visible);
            assert!(!f1.scores_visible);
            assert_eq!(f1.events.len(), 1);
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

            // Toggle scores via typed transport command -> reactive update exposes scores
            // in both event rows and focused header time.
            assert!(dispatch(SportsCommand {
                surface: f1.surface,
                mount: f1.mount,
                version: f1.version,
                action: f1.toggle_scores,
            }));
            let f2 = frame.get();
            assert!(f2.version > f1.version);
            assert!(f2.scores_visible);
            assert_eq!(f2.events[0].score, "88–84");
            assert!(f2.event_time.contains("88–84"));

            // Stale control rejection: direct Model::apply rejects controls not in store.controls().
            assert!(
                !Model::mount(first_store).apply(Action::Control(
                    crate::stores::sports::SportsControl::Next(EventKey("removed-game".into()))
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

            // Restore game-alpha before testing stale event navigation.
            first_store.publish(Some(Snapshot {
                events: vec![event(
                    "game-alpha",
                    "Northport",
                    "Lake City",
                    Some([88, 84]),
                )],
                ..Snapshot::default()
            }));
            let f2 = frame.get();

            // 2. Stale navigation after an event changes:
            // Capture action for game-alpha, then replace snapshot with game-beta.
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
                !Model::mount(first_store)
                    .apply(Action::ActivateEvent(EventKey("game-alpha".into()))),
                "removed event must be rejected even on direct Model::apply"
            );
            assert!(first_surfaces.panel_untracked().is_none());

            // 3. Old callbacks cannot affect a replacement mount:
            // Capture a valid command from mount #1, bind #2, then deliver delayed cleanup for #1.
            let old_mount_toggle = SportsCommand {
                surface: f3.surface,
                mount: f3.mount,
                version: f3.version,
                action: f3.toggle_scores,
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
                bind(0, Model::mount(store), touch);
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
}
