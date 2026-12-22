//! NSH transport for the Guide Repair `mixed-screens` panel and nonvirtualized
//! mapping actions.
//!
//! One mount lease per opening. Commands resolve strictly against the
//! `(surface, mount, version)` projection that emitted them and reject stale
//! candidate actions when guide sources refresh or when another modal covers
//! Guide Repair.

use crate::kit::facts::TouchHook;
pub(crate) use crate::library_ui::guide_repair_view::model::GuideRepairFrame as Frame;
use crate::library_ui::guide_repair_view::model::{Model, Projection};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct GuideRepairCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn paint(self, frame: &mut Frame) {
        self.paint_focus(frame);
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<Frame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
}

fn dispatch(command: GuideRepairCommand) {
    let GuideRepairCommand {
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
pub struct GuideRepairPilot;

#[module]
impl GuideRepairPilot {
    pub fn send(command: GuideRepairCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_epg::FeedId;
    use iptv_library::inspection::{CandidateRef, ChannelInfo, ChannelRef, TimeWindow};
    use iptv_library::{Choice, SourceId, guide_repair as repair_model};
    use iptv_nav::Action as NavAction;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{Frame, GuideRepairCommand, Model, Sessions, bind, dispatch};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::stores::fakes::guide_repair::{FakeGuideRepairPort, FakeGuideRepairState};
    use crate::stores::guide_repair::{GuideRepairHooks, GuideRepairStore};
    use crate::stores::ports::{BoxFuture, NoticePort, StoreNotice, TaskPort};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let _ = task
                .as_mut()
                .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        }
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }

    const WINDOW: TimeWindow = TimeWindow {
        from: 1_700_000_000,
        to: 1_700_003_600,
    };

    fn channel_key(id: &str) -> ChannelRef {
        ChannelRef {
            source: SourceId(1),
            content: iptv_providers::ContentId::from_stored(id),
        }
    }

    fn channel_info(id: &str, name: &str) -> ChannelInfo {
        ChannelInfo {
            key: channel_key(id),
            name: name.into(),
            number: None,
            hidden: false,
            blocked: false,
            epg_id: None,
            epg_name: None,
            choice: Choice::Automatic,
        }
    }

    fn configured(epg_channel: &str) -> repair_model::Target {
        repair_model::Target::Configured(CandidateRef {
            source: SourceId(1),
            feed: FeedId(4),
            incarnation: "generated".into(),
            epg_channel: epg_channel.into(),
        })
    }

    fn sample_preview(id: &str, digest: [u8; 32]) -> repair_model::Preview {
        repair_model::Preview {
            id: id.into(),
            digest,
            source: SourceId(1),
            created_at: WINDOW.from,
            expires_at: WINDOW.to,
            mapping_count: 1,
            indirect_count: 2,
            indirect_complete: true,
            mappings: vec![repair_model::MappingPreview {
                channel: channel_key("ch-1"),
                name: "Generated News".into(),
                before: Choice::Automatic,
                after: configured("news.epg"),
                explicit_replacement: false,
            }],
            feeds: Vec::new(),
            indirect: Vec::new(),
            next_mapping: None,
            next_indirect: None,
            expires_on_owner_close: true,
        }
    }

    fn current_frame(surface: usize) -> Frame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn guide_repair_pilot_rejects_stale_actions_on_source_refresh_fences_cover_and_preserves_keyboard_back()
     {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakeGuideRepairState::default());
        *state.channel.borrow_mut() = Some(channel_info("ch-1", "Generated News"));
        *state.preview.borrow_mut() = Some(Ok(sample_preview("plan-v1", [1; 32])));
        let touches = Rc::new(Cell::new(0usize));
        let t_hook = Rc::clone(&touches);

        let (owner, (store, covered)) = create_root(|| {
            let store = GuideRepairStore::new(
                FakeGuideRepairPort {
                    state: Rc::clone(&state),
                },
                ReadyTasks,
                Quiet,
                GuideRepairHooks {
                    protected_settings_if: Rc::new(|_, then| then()),
                    dismiss_inspection_input: Rc::new(|| {}),
                    inspection_cancel_token: Rc::new(|| None),
                },
            );
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Keys)),
            );
            let model = Model::mount(store, kit, move || covered.get());
            let touch = TouchHook::new(move || t_hook.set(t_hook.get() + 1));
            bind(0, model, touch);
            (store, covered)
        });

        store.add(channel_key("ch-1"), configured("news.epg"), WINDOW);
        let initial = current_frame(0);
        assert!(initial.open);
        assert!(!initial.covered);
        let preview_act = initial
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .expect("Preview action exposed")
            .action;

        // Positive: Preview action dispatches to GuideRepairStore and projects preview summary + Apply.
        dispatch(GuideRepairCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: preview_act,
        });
        let after_preview = current_frame(0);
        assert!(after_preview.version > initial.version);
        assert!(
            after_preview
                .rows
                .iter()
                .any(|r| r.id == "guide-repair-preview")
        );
        let stale_apply = after_preview
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-apply")
            .expect("Apply action exposed after preview")
            .action;

        // Simulate guide source refresh producing a new preview digest: bumps version and invalidates stale Apply.
        *state.preview.borrow_mut() = Some(Ok(sample_preview("plan-v2", [2; 32])));
        let re_preview = after_preview
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: after_preview.surface,
            mount: after_preview.mount,
            version: after_preview.version,
            action: re_preview,
        });
        let refreshed = current_frame(0);
        assert!(refreshed.version > after_preview.version);

        // Stale candidate Apply from plan-v1 must be rejected (0 apply calls).
        dispatch(GuideRepairCommand {
            surface: after_preview.surface,
            mount: after_preview.mount,
            version: after_preview.version,
            action: stale_apply,
        });
        assert!(
            state.calls.borrow().iter().all(|c| !c.starts_with("apply")),
            "stale Apply from pre-refresh plan must not reach port: {:?}",
            state.calls.borrow()
        );

        // Modal cover protection: covered=true disables and rejects even current-version Close.
        covered.set(true);
        let when_covered = current_frame(0);
        assert!(when_covered.covered);
        let covered_close = when_covered
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-close")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: when_covered.surface,
            mount: when_covered.mount,
            version: when_covered.version,
            action: covered_close,
        });
        assert!(store.is_open(), "covered Close must not close Guide Repair");

        // Rust owns keyboard focus and Back: moving Down focuses an action button; Back closes.
        covered.set(false);
        for _ in 0..4 {
            store.key(NavAction::MoveDown);
            if current_frame(0).actions.iter().any(|a| a.focused) {
                break;
            }
        }
        assert!(
            current_frame(0).actions.iter().any(|a| a.focused),
            "Rust keyboard navigation must reflect focus in TSX action buttons"
        );
        assert!(store.back());
        assert!(!store.is_open());

        owner.dispose();
    }

    #[test]
    fn guide_repair_pilot_rejects_stale_preview_after_same_count_target_replacement() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakeGuideRepairState::default());
        *state.channel.borrow_mut() = Some(channel_info("ch-1", "Generated News"));
        *state.preview.borrow_mut() = Some(Ok(sample_preview("plan-v1", [1; 32])));
        let touches = Rc::new(Cell::new(0usize));
        let t_hook = Rc::clone(&touches);

        let (owner, store) = create_root(|| {
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let store = GuideRepairStore::new(
                FakeGuideRepairPort {
                    state: Rc::clone(&state),
                },
                ReadyTasks,
                Quiet,
                GuideRepairHooks {
                    protected_settings_if: Rc::new(|_, then| then()),
                    dismiss_inspection_input: Rc::new(|| {}),
                    inspection_cancel_token: Rc::new(|| None),
                },
            );
            let model = Model::mount(store, kit, || false);
            bind(
                0,
                model,
                TouchHook::new(move || t_hook.set(t_hook.get() + 1)),
            );
            store
        });

        // 1. Add initial mapping for ch-1 before any preview.
        store.add(channel_key("ch-1"), configured("news.epg"), WINDOW);
        let before = current_frame(0);
        assert!(before.open);
        let preview_act = before
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .expect("Preview action exposed")
            .action;

        // Unchanged re-read must not bump version.
        assert_eq!(current_frame(0).version, before.version);

        // 2. Replace ch-1's target in place (same mapping count == 1, unchanged visible summary).
        store.add(channel_key("ch-1"), configured("wrong.epg"), WINDOW);
        let after = current_frame(0);
        assert!(
            after.version > before.version,
            "same-count target replacement must bump projection version (before={}, after={})",
            before.version,
            after.version
        );

        // 3. Stale Preview captured for news.epg must NOT invoke preview_repair.
        state.calls.borrow_mut().clear();
        dispatch(GuideRepairCommand {
            surface: before.surface,
            mount: before.mount,
            version: before.version,
            action: preview_act,
        });
        assert!(
            state
                .calls
                .borrow()
                .iter()
                .all(|c| !c.starts_with("preview")),
            "stale Preview must not reach port after target replacement: {:?}",
            state.calls.borrow()
        );
        assert_eq!(touches.get(), 0);

        // 4. Staged feed addition change (same channel count == 1, different addition evidence)
        // also bumps version and rejects stale Preview.
        let before_staged = current_frame(0);
        let staged_preview = before_staged
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        store.add(
            channel_key("ch-1"),
            repair_model::Target::Staged {
                evidence: iptv_library::inspection::ProbeEvidence {
                    stage: iptv_library::inspection::ProbeId("probe-a".into()),
                    source: SourceId(1),
                    feed: None,
                    incarnation: "staged-a".into(),
                    digest: [9; 32],
                    expires_at: WINDOW.to,
                },
                epg_channel: "staged.epg".into(),
                addition: None,
            },
            WINDOW,
        );
        let after_staged = current_frame(0);
        assert!(
            after_staged.version > before_staged.version,
            "staged addition change must bump projection version"
        );
        dispatch(GuideRepairCommand {
            surface: before_staged.surface,
            mount: before_staged.mount,
            version: before_staged.version,
            action: staged_preview,
        });
        assert!(
            state
                .calls
                .borrow()
                .iter()
                .all(|c| !c.starts_with("preview")),
            "stale Preview captured before staged addition change must not reach port"
        );

        // 5. Toggling replace_explicit in place (Row::Mapping) also bumps version and rejects stale Preview.
        let before_toggle = current_frame(0);
        let toggle_preview = before_toggle
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        store.activate(
            iptv_presentation::library::guide_repair_screen::Row::Mapping(channel_key("ch-1")),
        );
        let after_toggle = current_frame(0);
        assert!(
            after_toggle.version > before_toggle.version,
            "in-place replace_explicit toggle must bump projection version"
        );
        dispatch(GuideRepairCommand {
            surface: before_toggle.surface,
            mount: before_toggle.mount,
            version: before_toggle.version,
            action: toggle_preview,
        });
        assert!(
            state
                .calls
                .borrow()
                .iter()
                .all(|c| !c.starts_with("preview")),
            "stale Preview captured before toggle_replacement must not reach port"
        );

        // 5. Fresh Preview with the current version succeeds.
        let fresh_preview = after_toggle
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: after_toggle.surface,
            mount: after_toggle.mount,
            version: after_toggle.version,
            action: fresh_preview,
        });
        assert!(
            state
                .calls
                .borrow()
                .iter()
                .any(|c| c.starts_with("preview")),
            "fresh Preview must invoke port: {:?}",
            state.calls.borrow()
        );
        assert_eq!(touches.get(), 1);

        owner.dispose();
    }

    fn check_replayed_next_page(indirect_axis: bool) {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakeGuideRepairState::default());
        let (owner, store) = create_root(|| {
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let store = GuideRepairStore::new(
                FakeGuideRepairPort {
                    state: Rc::clone(&state),
                },
                ReadyTasks,
                Quiet,
                GuideRepairHooks {
                    protected_settings_if: Rc::new(|_, then| then()),
                    dismiss_inspection_input: Rc::new(|| {}),
                    inspection_cancel_token: Rc::new(|| None),
                },
            );
            bind(0, Model::mount(store, kit, || false), TouchHook::new(|| {}));
            store
        });
        let limit = repair_model::MAX_PREVIEW_PAGE;
        let total = repair_model::MAX_MAPPING_CHANGES;
        // Three real-sized pages on each axis, all from one immutable plan.
        // The mapping inputs and preview rows have the same source/content IDs.
        let mappings: Vec<_> = (0..total)
            .map(|i| {
                let id = format!("generated-{i}");
                let name = format!("Generated channel {i}");
                *state.channel.borrow_mut() = Some(channel_info(&id, &name));
                store.add(channel_key(&id), configured("generated.epg"), WINDOW);
                repair_model::MappingPreview {
                    channel: channel_key(&id),
                    name,
                    before: Choice::Automatic,
                    after: configured("generated.epg"),
                    explicit_replacement: false,
                }
            })
            .collect();
        let indirect: Vec<_> = (0..total)
            .map(|i| repair_model::IndirectEffect {
                channel: channel_key(&format!("generated-neighbour-{i}")),
                name: format!("Generated neighbour {i}"),
                before: None,
                after: Some(configured("generated.epg")),
                timing_changed: false,
                availability_unknown: false,
            })
            .collect();
        let page = |mapping: usize, effects: usize| {
            let mut preview = sample_preview("generated-plan", [8; 32]);
            preview.mapping_count = total;
            preview.indirect_count = total;
            preview.mappings = mappings.iter().skip(mapping).take(limit).cloned().collect();
            preview.indirect = indirect.iter().skip(effects).take(limit).cloned().collect();
            preview.next_mapping = (mapping + limit < total).then_some(mapping + limit);
            preview.next_indirect = (effects + limit < total).then_some(effects + limit);
            preview
        };
        *state.preview.borrow_mut() = Some(Ok(page(0, 0)));
        store.activate(iptv_presentation::library::guide_repair_screen::Row::Preview);
        let command = |frame: &Frame, id: &str| GuideRepairCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action: frame.actions.iter().find(|a| a.id == id).unwrap().action,
        };
        // Put the other axis on its middle page so the expected cursor
        // preserves a nonzero offset independently of the selected axis.
        use iptv_presentation::library::guide_repair_screen::Row;
        let (other_row, id, next, last) = if indirect_axis {
            (
                Row::MoreMappings,
                "guide-repair-action-more-indirect",
                (limit, limit),
                (limit, 2 * limit),
            )
        } else {
            (
                Row::MoreIndirect,
                "guide-repair-action-more-mappings",
                (limit, limit),
                (2 * limit, limit),
            )
        };
        let initial = if indirect_axis {
            (limit, 0)
        } else {
            (0, limit)
        };
        *state.page.borrow_mut() = Some(Ok(page(initial.0, initial.1)));
        store.activate(other_row);
        assert_eq!(*state.page_requests.borrow(), [initial]);
        let first = current_frame(0);
        *state.page.borrow_mut() = Some(Ok(page(next.0, next.1)));
        // Moving the Rust focus in pointer mode changes the screen state,
        // but not the projected buttons or the page identity.
        let focus = store.read_screen(|s| s.focus.clone());
        store.key(NavAction::MoveDown);
        assert_ne!(store.read_screen(|s| s.focus.clone()), focus);
        assert_eq!(current_frame(0).version, first.version);
        dispatch(command(&first, id));
        assert_eq!(*state.page_requests.borrow(), [initial, next]);
        let second = current_frame(0);
        *state.page.borrow_mut() = Some(Ok(page(last.0, last.1)));
        dispatch(command(&first, id));
        assert_eq!(
            *state.page_requests.borrow(),
            [initial, next],
            "replayed Next must not request the next page again"
        );
        dispatch(command(&second, id));
        assert_eq!(*state.page_requests.borrow(), [initial, next, last]);
        assert!(!current_frame(0).actions.iter().any(|a| a.id == id));
        owner.dispose();
    }

    #[test]
    fn guide_repair_pilot_rejects_replayed_next_mapping_page() {
        check_replayed_next_page(false);
    }

    #[test]
    fn guide_repair_pilot_rejects_replayed_next_indirect_page() {
        check_replayed_next_page(true);
    }

    #[test]
    fn peer_surfaces_isolate_same_source_reopen_and_reject_cross_surface_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let make_window = |surface: usize| {
            let state = Rc::new(FakeGuideRepairState::default());
            *state.channel.borrow_mut() = Some(channel_info("ch-1", "Generated News"));
            *state.preview.borrow_mut() = Some(Ok(sample_preview("plan-v1", [1; 32])));
            let touches = Rc::new(Cell::new(0usize));
            let touches_hook = Rc::clone(&touches);
            let state_for_root = Rc::clone(&state);
            let (owner, store) = create_root(move || {
                let store = GuideRepairStore::new(
                    FakeGuideRepairPort {
                        state: state_for_root,
                    },
                    ReadyTasks,
                    Quiet,
                    GuideRepairHooks {
                        protected_settings_if: Rc::new(|_, then| then()),
                        dismiss_inspection_input: Rc::new(|| {}),
                        inspection_cancel_token: Rc::new(|| None),
                    },
                );
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let _frame = bind(
                    surface,
                    Model::mount(store, kit, || false),
                    TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
                );
                store
            });
            store.add(channel_key("ch-1"), configured("news.epg"), WINDOW);
            state.calls.borrow_mut().clear();
            (owner, store, state, touches)
        };

        let (main_owner, _main_store, main_state, main_touches) = make_window(0);
        let (peer_old_owner, _peer_old_store, peer_old_state, peer_old_touches) = make_window(2);

        let main_frame = current_frame(0);
        let peer_old_frame = current_frame(2);
        assert!(main_frame.open && peer_old_frame.open);
        assert_eq!(main_frame.surface, 0);
        assert_eq!(peer_old_frame.surface, 2);
        assert_ne!(main_frame.mount, peer_old_frame.mount);

        // Reopen peer surface 2 on the same SourceId(1) before disposing the old owner.
        let (peer_new_owner, _peer_new_store, peer_new_state, peer_new_touches) = make_window(2);
        let peer_new_frame = current_frame(2);
        assert!(peer_new_frame.mount > peer_old_frame.mount);

        let preview_action = |f: &Frame| {
            f.actions
                .iter()
                .find(|a| a.id == "guide-repair-action-preview")
                .expect("Preview action")
                .action
        };
        let preview_calls = |s: &Rc<FakeGuideRepairState>| {
            s.calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("preview"))
                .count()
        };

        // Stale peer 2 mount and cross-surface (0 using peer 2 mount) are both rejected.
        dispatch(GuideRepairCommand {
            surface: peer_old_frame.surface,
            mount: peer_old_frame.mount,
            version: peer_old_frame.version,
            action: preview_action(&peer_old_frame),
        });
        dispatch(GuideRepairCommand {
            surface: 0,
            mount: peer_new_frame.mount,
            version: peer_new_frame.version,
            action: preview_action(&peer_new_frame),
        });
        assert_eq!(preview_calls(&main_state), 0);
        assert_eq!(preview_calls(&peer_old_state), 0);
        assert_eq!(preview_calls(&peer_new_state), 0);
        assert_eq!(main_touches.get(), 0);
        assert_eq!(peer_old_touches.get(), 0);
        assert_eq!(peer_new_touches.get(), 0);

        // Late cleanup of the retired peer 2 owner must not disturb the successor or main.
        peer_old_owner.dispose();
        assert!(current_frame(2).open);
        assert_eq!(current_frame(2).mount, peer_new_frame.mount);
        assert!(current_frame(0).open);
        assert_eq!(current_frame(0).mount, main_frame.mount);

        // Fresh Preview on peer 2 routes only to peer 2; main stays untouched.
        dispatch(GuideRepairCommand {
            surface: peer_new_frame.surface,
            mount: peer_new_frame.mount,
            version: peer_new_frame.version,
            action: preview_action(&peer_new_frame),
        });
        assert_eq!(preview_calls(&peer_new_state), 1);
        assert_eq!(preview_calls(&main_state), 0);
        assert_eq!(peer_new_touches.get(), 1);
        assert_eq!(main_touches.get(), 0);

        // Fresh Preview on main routes only to main.
        dispatch(GuideRepairCommand {
            surface: main_frame.surface,
            mount: main_frame.mount,
            version: main_frame.version,
            action: preview_action(&main_frame),
        });
        assert_eq!(preview_calls(&main_state), 1);
        assert_eq!(main_touches.get(), 1);

        peer_new_owner.dispose();
        main_owner.dispose();
    }

    #[test]
    fn guide_repair_pilot_projects_feeds_refreshes_live_and_rejects_stale_actions_on_feed_change() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakeGuideRepairState::default());
        *state.channel.borrow_mut() = Some(channel_info("ch-1", "Generated News"));
        let mut p1 = sample_preview("plan-feeds", [7; 32]);
        p1.feeds = vec![
            repair_model::FeedPreview {
                feed: None,
                name: "North Feed".into(),
                added: true,
                removed: false,
                before_enabled: None,
                after_enabled: Some(true),
                before_shift_minutes: None,
                after_shift_minutes: Some(30),
                before_position: None,
                after_position: Some(0),
            },
            repair_model::FeedPreview {
                feed: Some(FeedId(2)),
                name: String::new(),
                added: false,
                removed: false,
                before_enabled: Some(true),
                after_enabled: Some(false),
                before_shift_minutes: Some(-15),
                after_shift_minutes: Some(0),
                before_position: Some(0),
                after_position: Some(1),
            },
        ];
        *state.preview.borrow_mut() = Some(Ok(p1.clone()));

        let touches = Rc::new(Cell::new(0usize));
        let touches_hook = Rc::clone(&touches);
        let (owner, (store, input)) = create_root(|| {
            let input = signal(crate::Input::Keys);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            let store = GuideRepairStore::new(
                FakeGuideRepairPort {
                    state: Rc::clone(&state),
                },
                ReadyTasks,
                Quiet,
                GuideRepairHooks {
                    protected_settings_if: Rc::new(|_, then| then()),
                    dismiss_inspection_input: Rc::new(|| {}),
                    inspection_cancel_token: Rc::new(|| None),
                },
            );
            bind(
                0,
                Model::mount(store, kit, || false),
                TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
            );
            (store, input)
        });

        store.add(channel_key("ch-1"), configured("news.epg"), WINDOW);
        let initial = current_frame(0);
        let preview_act = initial
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: preview_act,
        });

        // Feed summary rows project into GuideRepairFrame.rows (read-only, action == 0)
        // with localized fallback "Guide sources" for unnamed feeds.
        let f1 = current_frame(0);
        let feed_rows: Vec<_> = f1
            .rows
            .iter()
            .filter(|r| r.id == "guide-repair-feed")
            .collect();
        assert_eq!(feed_rows.len(), 2);
        assert_eq!(feed_rows[0].title, "North Feed");
        assert_eq!(feed_rows[0].subtitle, "Add → On · 30 · #1");
        assert_eq!(feed_rows[0].action, 0);
        assert_eq!(feed_rows[1].title, "Guide sources");
        assert_eq!(feed_rows[1].subtitle, "On → Off · -15 → 0 · #1 → #2");
        assert_eq!(feed_rows[1].action, 0);

        // Keyboard -> pointer switch preserves stamp via Panel::paint while feed rows stay unfocused.
        input.set(crate::Input::Pointer);
        let painted = current_frame(0);
        assert_eq!(painted.version, f1.version);
        assert!(
            painted
                .rows
                .iter()
                .filter(|r| r.id == "guide-repair-feed")
                .all(|r| !r.focused)
        );

        // Live refresh mutating only the feed summary (even with same preview_id/digest)
        // updates rows, bumps version, and rejects a stale pre-refresh Apply command.
        let stale_apply = f1
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-apply")
            .unwrap()
            .action;
        let mut p2 = p1;
        p2.feeds[0].after_shift_minutes = Some(60);
        *state.preview.borrow_mut() = Some(Ok(p2));
        let re_preview = f1
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-preview")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: f1.surface,
            mount: f1.mount,
            version: f1.version,
            action: re_preview,
        });
        let f2 = current_frame(0);
        assert!(f2.version > f1.version);
        let refreshed_feeds: Vec<_> = f2
            .rows
            .iter()
            .filter(|r| r.id == "guide-repair-feed")
            .collect();
        assert_eq!(refreshed_feeds[0].subtitle, "Add → On · 60 · #1");

        state.calls.borrow_mut().clear();
        dispatch(GuideRepairCommand {
            surface: f1.surface,
            mount: f1.mount,
            version: f1.version,
            action: stale_apply,
        });
        assert!(
            state.calls.borrow().iter().all(|c| !c.starts_with("apply")),
            "stale Apply captured before feed refresh must be rejected"
        );

        // Fresh Apply succeeds.
        let fresh_apply = f2
            .actions
            .iter()
            .find(|a| a.id == "guide-repair-action-apply")
            .unwrap()
            .action;
        dispatch(GuideRepairCommand {
            surface: f2.surface,
            mount: f2.mount,
            version: f2.version,
            action: fresh_apply,
        });
        assert!(
            state.calls.borrow().iter().any(|c| c.starts_with("apply")),
            "fresh Apply after feed refresh must succeed"
        );

        owner.dispose();
    }
}
