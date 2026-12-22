//! NSH transport for the per-window missing-favorites banner.
use super::session::{Panel, Sessions, Stamp};
pub(crate) use crate::guide::grid::missing_favorites::{
    MissingFavoritesBannerFrame, Model, Projection,
};
use crate::kit::facts::TouchHook;
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct MissingFavoritesCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl MissingFavoritesCommand {
    fn stamp(&self) -> Stamp {
        Stamp {
            surface: self.surface,
            mount: self.mount,
            version: self.version,
        }
    }
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = MissingFavoritesBannerFrame;
    fn visible(self) -> bool {
        self.open()
    }
    fn project(self) -> Projection {
        self.project()
    }
    fn frame(p: &Projection, _: Stamp) -> Self::Frame {
        p.frame.clone()
    }
}

// Visual banner stays mounted while covered (e.g. Review confirmation modal);
// commands require a live uncovered stamp.
#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Actions {
    type Projection = Projection;
    type Frame = Option<Stamp>;
    fn visible(self) -> bool {
        self.0.interactive()
    }
    fn project(self) -> Projection {
        self.0.project()
    }
    fn frame(_: &Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind(
    surface: usize,
    model: Model,
    touch: TouchHook,
) -> Memo<MissingFavoritesBannerFrame> {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), Some(touch));
    let visual = Sessions::<Model>::frame(surface as u32);
    let stamp = Sessions::<Actions>::frame(surface as u32);
    computed(move || {
        let mut frame = visual.get();
        frame.surface = surface as u32;
        if let Some(stamp) = stamp.get() {
            frame.mount = stamp.mount;
            frame.version = stamp.version;
        }
        frame
    })
}

fn send(command: MissingFavoritesCommand) {
    Sessions::<Actions>::send(command.stamp(), |p| {
        p.allows(command.action).then(|| {
            let action = command.action;
            move |actions: Actions| actions.0.apply(action)
        })
    });
}

#[module]
pub struct MissingFavoritesPilot;
#[module]
impl MissingFavoritesPilot {
    pub fn send(command: MissingFavoritesCommand, _cx: &mut ModuleCx) {
        send(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guide::grid::missing_favorites::{ACTION_DISMISS, ACTION_REVIEW};
    use crate::stores::guide::{GuideHooks, GuideStore};
    use iptv_core::guide::{Schedule, SyntheticSchedule};
    use iptv_presentation::lists::{ALL, ChannelList};
    use iptv_runtime::model::SourceId;
    use std::cell::Cell;
    use std::rc::Rc;

    fn test_guide(
        missing: Signal<Option<Vec<(SourceId, String)>>>,
        confirm_count: Rc<Cell<usize>>,
        dismiss_count: Rc<Cell<usize>>,
    ) -> GuideStore {
        let catalog: Rc<dyn Schedule> = Rc::new(SyntheticSchedule);
        let list = Rc::new(ChannelList::build(ALL, &*catalog, &[], &[]));
        let hooks = GuideHooks {
            missing_favorites_banner: Rc::new(move || missing.get()),
            missing_favorites_summary: Rc::new(|keys| format!("{} missing favorites", keys.len())),
            missing_favorites_confirm_removal: Rc::new(move || {
                confirm_count.set(confirm_count.get() + 1);
            }),
            missing_favorites_dismiss: Rc::new(move || {
                dismiss_count.set(dismiss_count.get() + 1);
            }),
            ..GuideHooks::default()
        };
        GuideStore::new(list, hooks)
    }

    fn cmd(frame: &MissingFavoritesBannerFrame, action: u32) -> MissingFavoritesCommand {
        MissingFavoritesCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
        }
    }

    #[test]
    fn missing_favorites_banner_routes_review_dismiss_fences_cover_and_key_replacement() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let missing = signal(Some(vec![(SourceId(1), "ch-a".to_owned())]));
            let confirms = Rc::new(Cell::new(0usize));
            let dismisses = Rc::new(Cell::new(0usize));
            let store = test_guide(missing, Rc::clone(&confirms), Rc::clone(&dismisses));
            let covered = signal(false);
            let touches = Rc::new(Cell::new(0usize));
            let touches_c = Rc::clone(&touches);
            let frame = bind(
                1,
                Model::new(
                    store,
                    computed(|| true),
                    computed(move || covered.get()),
                    computed(|| 1.0),
                    computed(|| 1.0),
                ),
                TouchHook::new(move || touches_c.set(touches_c.get() + 1)),
            );

            let initial = frame.get();
            assert!(initial.visible);
            assert_eq!(initial.surface, 1);
            assert!(initial.show_actions);
            assert_eq!(initial.summary, "1 missing favorites");
            assert_eq!(initial.review_action, ACTION_REVIEW);
            assert_eq!(initial.dismiss_action, ACTION_DISMISS);
            assert_ne!(initial.mount, 0);

            // Cover (e.g. Review confirmation dialog): visual stays mounted, commands muted.
            covered.set(true);
            let while_covered = frame.get();
            assert!(while_covered.visible);
            assert_eq!(while_covered.surface, initial.surface);
            assert_eq!(while_covered.summary, "1 missing favorites");
            assert_eq!(while_covered.mount, 0);
            send(cmd(&initial, ACTION_REVIEW));
            send(cmd(&while_covered, ACTION_REVIEW));
            assert_eq!(confirms.get(), 0);
            assert_eq!(touches.get(), 0);

            // Uncover bumps version; pre-cover stamp stays rejected.
            covered.set(false);
            let uncovered = frame.get();
            assert_ne!(uncovered.version, initial.version);
            send(cmd(&initial, ACTION_REVIEW));
            assert_eq!(confirms.get(), 0);

            // Replace missing set with same count (identical visible summary) but different key:
            // revision must bump and reject stale Review/Dismiss commands.
            missing.set(Some(vec![(SourceId(1), "ch-b".to_owned())]));
            send(cmd(&uncovered, ACTION_REVIEW));
            assert_eq!(confirms.get(), 0);
            let replaced = frame.get();
            assert_ne!(replaced.version, uncovered.version);

            // Valid Review and Dismiss dispatch through the store hooks.
            send(cmd(&replaced, ACTION_REVIEW));
            assert_eq!(confirms.get(), 1);
            assert_eq!(touches.get(), 1);
            send(cmd(&replaced, ACTION_DISMISS));
            assert_eq!(dismisses.get(), 1);
            assert_eq!(touches.get(), 2);

            // Unknown action rejected.
            send(cmd(&replaced, 99));
            assert_eq!(confirms.get(), 1);
            assert_eq!(dismisses.get(), 1);

            // Clearing missing favorites hides the banner and rejects further commands.
            missing.set(None);
            assert!(!frame.get().visible);
            send(cmd(&replaced, ACTION_REVIEW));
            assert_eq!(confirms.get(), 1);
        });
        owner.dispose();
    }

    #[test]
    fn covered_peers_keep_distinct_banner_keys_and_reject_review_commands() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            let missing = signal(Some(vec![(SourceId(1), "generated-missing".to_owned())]));
            let covered = signal(false);
            let windows: Vec<_> = (0..iptv_core::multiview::MAX_SURFACES)
                .map(|surface| {
                    let confirms = Rc::new(Cell::new(0));
                    let store = test_guide(missing, Rc::clone(&confirms), Rc::new(Cell::new(0)));
                    let frame = bind(
                        surface,
                        Model::new(
                            store,
                            computed(|| true),
                            computed(move || surface != 0 && covered.get()),
                            computed(|| 1.0),
                            computed(|| 1.0),
                        ),
                        TouchHook::new(|| {}),
                    );
                    (frame, frame.get(), confirms)
                })
                .collect();

            covered.set(true);
            for (surface, (frame, before, confirms)) in windows.into_iter().enumerate() {
                let shown = frame.get();
                assert!(shown.visible);
                assert_eq!(shown.summary, before.summary);
                assert_eq!(
                    shown.render_key(),
                    format!("missing-favorites-banner:{surface}")
                );
                if surface == 0 {
                    send(cmd(&shown, ACTION_REVIEW));
                    assert_eq!(confirms.get(), 1);
                } else {
                    assert_eq!((shown.mount, shown.version), (0, 0));
                    send(cmd(&before, ACTION_REVIEW));
                    send(cmd(&shown, ACTION_REVIEW));
                    assert_eq!(confirms.get(), 0);
                }
            }
        });
        root.dispose();
    }

    #[test]
    fn tv_remote_hides_banner_actions_and_peer_surfaces_isolate_commands_and_cleanup() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            // TV remote mode hides actions and rejects Review/Dismiss commands.
            let missing_tv = signal(Some(vec![(SourceId(1), "ch-tv".to_owned())]));
            let confirms_tv = Rc::new(Cell::new(0usize));
            let dismisses_tv = Rc::new(Cell::new(0usize));
            let store_tv = test_guide(
                missing_tv,
                Rc::clone(&confirms_tv),
                Rc::clone(&dismisses_tv),
            );
            let (tv_owner, tv_frame) = nsh_core::element::create_root(|| {
                bind(
                    0,
                    Model::new(
                        store_tv,
                        computed(|| false),
                        computed(|| false),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    TouchHook::new(|| {}),
                )
            });
            let snap_tv = tv_frame.get();
            assert!(snap_tv.visible);
            assert!(!snap_tv.show_actions);
            assert_eq!(snap_tv.review_action, 0);
            assert_eq!(snap_tv.dismiss_action, 0);
            send(cmd(&snap_tv, ACTION_REVIEW));
            send(cmd(&snap_tv, ACTION_DISMISS));
            assert_eq!(confirms_tv.get(), 0);
            assert_eq!(dismisses_tv.get(), 0);
            tv_owner.dispose();

            // Peer surface 1 isolation and overlapping late-cleanup safety.
            let missing_a = signal(Some(vec![(SourceId(1), "peer-a".to_owned())]));
            let confirms_a = Rc::new(Cell::new(0usize));
            let store_a = test_guide(missing_a, Rc::clone(&confirms_a), Rc::new(Cell::new(0)));

            let missing_b = signal(Some(vec![(SourceId(2), "peer-b".to_owned())]));
            let confirms_b = Rc::new(Cell::new(0usize));
            let store_b = test_guide(missing_b, Rc::clone(&confirms_b), Rc::new(Cell::new(0)));

            let (owner_a, frame_a) = nsh_core::element::create_root(|| {
                bind(
                    1,
                    Model::new(
                        store_a,
                        computed(|| true),
                        computed(|| false),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    TouchHook::new(|| {}),
                )
            });
            let snap_a = frame_a.get();
            assert_eq!(snap_a.surface, 1);

            let (owner_b, frame_b) = nsh_core::element::create_root(|| {
                bind(
                    1,
                    Model::new(
                        store_b,
                        computed(|| true),
                        computed(|| false),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    TouchHook::new(|| {}),
                )
            });
            let snap_b = frame_b.get();
            assert_eq!(snap_b.surface, 1);
            assert_ne!(snap_b.mount, snap_a.mount);

            // Late cleanup of owner_a preserves owner_b and rejects snap_a.
            owner_a.dispose();
            send(cmd(&snap_a, ACTION_REVIEW));
            assert_eq!(confirms_a.get(), 0);
            assert_eq!(confirms_b.get(), 0);

            // Cross-surface mismatch rejected; valid snap_b dispatches to store_b.
            send(MissingFavoritesCommand {
                surface: 0,
                mount: snap_b.mount,
                version: snap_b.version,
                action: ACTION_REVIEW,
            });
            assert_eq!(confirms_b.get(), 0);
            send(cmd(&snap_b, ACTION_REVIEW));
            assert_eq!(confirms_b.get(), 1);
            owner_b.dispose();
        });
        root.dispose();
    }
}
