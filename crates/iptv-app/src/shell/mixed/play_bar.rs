//! Versioned Play Bar actions. Older bundles can still place the native slider.
use super::session::{NativeView, Panel, Sessions, Stamp};
use crate::playback::play_bar::mixed::{Model, PlayBarFrame, Projection};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct PlayBarSelection {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = PlayBarFrame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Projection {
        Model::project(self)
    }
    fn frame(p: &Projection, stamp: Stamp) -> Self::Frame {
        PlayBarFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

impl NativeView for Model {
    fn native_visible(self) -> bool {
        self.volume_offered()
    }

    fn render_native(self, current: impl Fn() -> bool + 'static) -> AnyElement {
        self.render_volume(current)
    }
}

pub(crate) fn bind(surface: usize, model: Model) {
    // The feature model owns pointer notification so zap shortcuts keep
    // their existing special touch behavior.
    Sessions::bind(surface, model, None);
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativePlayBarVolumeProps {
    pub surface: Prop<u32>,
    pub mount: Prop<u32>,
}

#[component]
pub fn NativePlayBarVolume(props: NativePlayBarVolumeProps) -> impl IntoElement {
    dynamic(move || {
        let surface = props.surface.get() as usize;
        let mount = props.mount.get();
        untracked(|| Sessions::<Model>::render_native(surface, mount))
    })
}

#[module]
pub struct PlayBarPilot;
#[module]
impl PlayBarPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PlayBarFrame> {
        Sessions::<Model>::frame(surface)
    }
    // Subscribe to the current binding before following its level. A closed or
    // replaced surface cannot keep reading a retired player's volume memo.
    pub fn volume_level(surface: u32, _cx: &mut ModuleCx) -> Memo<u32> {
        let frame = Sessions::<Model>::frame(surface);
        computed(move || {
            if !frame.with(|f| f.open) {
                return 0;
            }
            Sessions::<Model>::inspect(surface as usize, |p| p.volume)
                .flatten()
                .map_or(0, |level| level.get())
        })
    }

    pub fn set_volume(
        surface: u32,
        mount: u32,
        version: u32,
        level: f64,
        _cx: &mut ModuleCx,
    ) -> bool {
        if !(0.0..=100.0).contains(&level) || level.fract() != 0.0 {
            return false;
        }
        Sessions::<Model>::send(
            Stamp {
                surface,
                mount,
                version,
            },
            |p| {
                p.volume?;
                Some(move |model: Model| model.set_volume(level as i32))
            },
        )
    }

    pub fn send(selection: PlayBarSelection, _cx: &mut ModuleCx) -> bool {
        Sessions::<Model>::send(
            Stamp {
                surface: selection.surface,
                mount: selection.mount,
                version: selection.version,
            },
            |p| p.resolve(selection.action),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::playback::play_bar::info::Header;
    use crate::stores::{
        fakes::play_bar::{FakePlayBarPort, FakePlayBarState, hooks},
        play_bar::{ActionTarget, PlayBarHooks, PlayBarStore},
    };
    use iptv_presentation::play_bar::{Control, layout::Arrangement};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Instant,
    };

    #[component]
    fn ProgressProbe() -> impl IntoElement {
        let video_size = signal(None);
        let (root, header_frame) = nsh_core::element::create_root(|| {
            crate::kit::viewport::provide(Size::new(px(480.0), px(720.0)));
            let token = signal(1u64);
            let paused = signal(false);
            let elapsed = signal(0i32);
            let covered = signal(false);
            let shown = signal(true);
            let busy = signal(false);
            let overflow = signal(Control::Guide);
            let calls = Rc::new(RefCell::new(Vec::new()));
            let touches = Rc::new(Cell::new(0));
            let action_calls = calls.clone();
            let touch_count = touches.clone();
            let store = PlayBarStore::new(
                FakePlayBarPort {
                    state: Rc::new(FakePlayBarState::default()),
                },
                PlayBarHooks {
                    action_target: Rc::new(move || {
                        // VOD metadata can publish a progress sample without changing target.
                        let _ = elapsed.get();
                        Some(ActionTarget {
                            token: token.get(),
                            ..ActionTarget::default()
                        })
                    }),
                    video_size: Rc::new(move || video_size.get()),
                    seek_elapsed: Rc::new(move || Some((elapsed.get(), 1000))),
                    play_again: Rc::new(move || {
                        let _ = elapsed.get();
                        false
                    }),
                    cast_paused: Rc::new(move || paused.get()),
                    cast_paused_intent: Rc::new(move || busy.get()),
                    layer_accessibility_hidden: Rc::new(move || covered.get()),
                    activate: Rc::new(move |control, _| action_calls.borrow_mut().push(control)),
                    ..hooks()
                },
            );
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let layout = computed(move || Arrangement {
                row: vec![Control::PlayPause, Control::More],
                more: vec![overflow.get()],
                label_live_games: false,
            });
            let model = Model::mount(
                store,
                kit,
                TouchHook::new(move || touch_count.set(touch_count.get() + 1)),
                layout,
                computed(move || shown.get()),
            );
            bind(2, model);
            let header = Header::new(store);
            (
                token, paused, elapsed, covered, shown, busy, overflow, calls, touches, header,
            )
        });
        let (token, paused, elapsed, covered, shown, busy, overflow, calls, touches, header) =
            header_frame;
        let header_frame = root.run(|| computed(move || header.frame()));
        let frame = Sessions::<Model>::frame(2);
        let first = frame.get();
        let action = first
            .groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|item| item.id == "play-bar-play-pause")
            .unwrap()
            .action;
        let send = |f: &PlayBarFrame, action| {
            Sessions::<Model>::send(
                Stamp {
                    surface: f.surface,
                    mount: f.mount,
                    version: f.version,
                },
                |p| p.resolve(action),
            )
        };
        assert!(first.open);
        assert!(!send_volume(&first, 50.0)); // No volume in this row.
        let initial_header = header_frame.get();
        let start = Instant::now();
        for tick in 1..=1000 {
            elapsed.set(tick);
            assert_eq!(frame.get(), first);
            assert_eq!(header_frame.get(), initial_header);
        }
        eprintln!(
            "PLAYBAR_PROBE 1000 simulated elapsed updates: {:?}, zero extra frame revisions",
            start.elapsed()
        );
        video_size.set(Some((1920, 1080)));
        assert_eq!(header_frame.get().resolution.as_deref(), Some("1080p"));
        assert_eq!(frame.get(), first);
        assert!(send(&first, action));
        assert_eq!(calls.borrow().as_slice(), &[Control::PlayPause]);
        assert_eq!(touches.get(), 1);

        // Stale pause/play selections captured before a pause transition must be rejected.
        paused.set(true);
        let paused_frame = frame.get();
        assert!(paused_frame.version > first.version);
        assert!(
            paused_frame
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .any(|item| item.id == "play-bar-play-pause" && item.pressed == Some(false))
        );
        assert!(!send(&first, action));
        paused.set(false);
        let resumed_frame = frame.get();
        assert!(resumed_frame.version > paused_frame.version);
        assert!(
            resumed_frame
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .any(|item| item.id == "play-bar-play-pause" && item.pressed == Some(true))
        );
        assert!(!send(&paused_frame, action));
        assert_eq!(calls.borrow().as_slice(), &[Control::PlayPause]);
        assert_eq!(touches.get(), 1);

        busy.set(true);
        let waiting = frame.get();
        assert!(waiting.version > resumed_frame.version);
        assert!(
            waiting
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .any(|item| item.id == "play-bar-play-pause" && item.busy)
        );
        assert!(!send(&resumed_frame, action));
        busy.set(false);
        let ready = frame.get();
        token.set(2);
        let target_changed = frame.get();
        assert!(target_changed.version > ready.version);
        assert!(!send(&ready, action));
        // More's visible label can stay equal while its native options change.
        overflow.set(Control::Channels);
        let changed = frame.get();
        assert!(changed.version > target_changed.version);
        assert!(!send(&target_changed, action));
        covered.set(true);
        assert!(!send(&changed, action));
        assert!(!frame.get().open);
        covered.set(false);
        let uncovered = frame.get();
        assert!(uncovered.version > changed.version);
        assert!(!send(&changed, action));
        assert!(send(&uncovered, action));
        shown.set(false);
        assert!(!send(&uncovered, action));
        assert!(!frame.get().open);
        shown.set(true);
        let reopened = frame.get();
        assert!(!send(&uncovered, action));
        assert_eq!(touches.get(), 2);
        assert_eq!(
            calls.borrow().as_slice(),
            &[Control::PlayPause, Control::PlayPause]
        );
        root.dispose();
        assert!(!send(&reopened, action));
        assert!(!frame.get().open);
        view()
            .size(px(100.0))
            .test_id("play-bar-probe-passed")
            .child(text("probe passed"))
    }

    #[test]
    fn progress_samples_keep_actions_live_but_target_cover_and_mount_changes_retire_them() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ProgressProbe>()),
        )
        .unwrap();
        app.wait_for("id:play-bar-probe-passed").unwrap();
    }

    fn send_frame(frame: &PlayBarFrame, action: u32) -> bool {
        PlayBarPilot::send(
            PlayBarSelection {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action,
            },
            &mut ModuleCx::default(),
        )
    }

    fn send_volume(frame: &PlayBarFrame, level: f64) -> bool {
        PlayBarPilot::set_volume(
            frame.surface,
            frame.mount,
            frame.version,
            level,
            &mut ModuleCx::default(),
        )
    }

    fn pause_action(frame: &PlayBarFrame) -> u32 {
        frame
            .groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|item| item.id == "play-bar-play-pause")
            .unwrap()
            .action
    }

    fn volume_owner(
        surface: usize,
        shown: Signal<bool>,
        actions: Signal<u32>,
        touches: Signal<u32>,
        writes: Signal<u32>,
    ) -> Owner {
        nsh_core::element::create_root(move || {
            crate::kit::viewport::provide(Size::new(px(1280.0), px(720.0)));
            let audible = signal(100u8);
            let store = PlayBarStore::new(
                FakePlayBarPort {
                    state: Rc::new(FakePlayBarState::default()),
                },
                PlayBarHooks {
                    activate: Rc::new(move |control, _| {
                        assert_eq!(control, Control::PlayPause);
                        actions.update(|n| *n += 1);
                    }),
                    audible_volume: Rc::new(move || audible.get()),
                    set_volume: Rc::new(move |level| {
                        audible.set(level.try_into().unwrap());
                        writes.update(|n| *n += 1);
                    }),
                    ..hooks()
                },
            );
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let layout = computed(|| Arrangement {
                row: vec![Control::Volume, Control::PlayPause],
                more: Vec::new(),
                label_live_games: false,
            });
            bind(
                surface,
                Model::mount(
                    store,
                    kit,
                    TouchHook::new(move || touches.update(|n| *n += 1)),
                    layout,
                    computed(move || shown.get()),
                ),
            );
        })
        .0
    }

    #[component]
    fn VolumeLifecycleProbe() -> impl IntoElement {
        let shown = signal(true);
        let first_actions = signal(0u32);
        let first_touches = signal(0u32);
        let first_writes = signal(0u32);
        let second_actions = signal(0u32);
        let second_touches = signal(0u32);
        let second_writes = signal(0u32);
        let first_owner = volume_owner(1, shown, first_actions, first_touches, first_writes);
        let peer_owner = volume_owner(0, signal(true), signal(0), signal(0), signal(0));
        cleanup(move || peer_owner.dispose());
        let second_owner = stored(None::<Owner>);
        let frame = PlayBarPilot::frame(1, &mut ModuleCx::default());
        let level = PlayBarPilot::volume_level(1, &mut ModuleCx::default());
        let initial = frame.get_untracked();
        let first_mount = initial.mount;
        let phase = signal("first mounted");
        let late = signal(false);
        let late_mount = signal(first_mount);
        let first_baseline = stored(0u32);
        let button = |id: &'static str| view().test_id(id).p(px(8.0)).child(text(id));

        view()
            .child(text(move || phase.get()))
            .child(when(
                move || first_writes.get() > 0,
                || text("first volume used"),
            ))
            .child(when(
                move || second_writes.get() > 0,
                || text("second volume used"),
            ))
            // Keep this concrete mounted control alive independently of its owning session
            // to deliver a late touch after hiding and after replacement.
            .child(
                view()
                    .test_id("old-host")
                    .child(native_play_bar_volume().surface(1u32).mount(first_mount)),
            )
            .child(when(
                move || frame.get().open,
                move || {
                    view().test_id("current-host").child(
                        native_play_bar_volume()
                            .surface(1u32)
                            .mount(move || frame.get().mount),
                    )
                },
            ))
            .child(when(
                move || late.get(),
                move || {
                    view()
                        .test_id("late-host")
                        .h(px(24.0))
                        .child(native_play_bar_volume().surface(1u32).mount(late_mount))
                },
            ))
            .child(
                view()
                    .test_id("wrong-surface")
                    .h(px(24.0))
                    .child(native_play_bar_volume().surface(0u32).mount(first_mount)),
            )
            .child(button("reject-omitted").on_press(move || {
                let current = frame.get_untracked();
                assert!(
                    current
                        .groups
                        .iter()
                        .flat_map(|g| &g.items)
                        .any(|item| item.volume && item.action == 0)
                );
                let before = first_writes.get_untracked();
                for invalid in [-1.0, 101.0, 0.5, f64::NAN, f64::INFINITY] {
                    assert!(!send_volume(&current, invalid));
                }
                let mut wrong = current.clone();
                wrong.surface = 0;
                assert!(!send_volume(&wrong, 50.0));
                assert_eq!(first_writes.get_untracked(), before);
                for sample in [0u32, 62, 100] {
                    assert!(send_volume(&current, f64::from(sample)));
                    assert_eq!(level.get_untracked(), sample);
                }
                assert_eq!(first_writes.get_untracked(), before + 3);
                for _ in 0..3 {
                    assert!(!send_frame(&current, 0));
                    assert!(!send_frame(&current, 99));
                }
                assert_eq!(frame.get_untracked().version, current.version);
                assert_eq!(first_actions.get_untracked(), 0);
                assert_eq!(first_touches.get_untracked(), 0);
                phase.set("omitted rejected");
            }))
            .child(button("hide").on_press(move || {
                first_baseline.replace(first_writes.get_untracked());
                let old = frame.get_untracked();
                shown.set(false);
                assert!(!send_volume(&old, 77.0));
                assert!(!send_frame(&old, pause_action(&old)));
                late.set(true);
                phase.set("hidden");
            }))
            .child(button("check-stale").on_press(move || {
                assert_eq!(first_writes.get_untracked(), first_baseline.get());
                phase.set("stale touch rejected");
            }))
            .child(button("show").on_press(move || {
                late.set(false);
                shown.set(true);
                assert_eq!(frame.get_untracked().mount, first_mount);
                assert!(!send_volume(&initial, 23.0));
                phase.set("shown again");
            }))
            .child(button("check-restored").on_press(move || {
                assert!(first_writes.get_untracked() > first_baseline.get());
                phase.set("restored touch accepted");
            }))
            .child(button("replace").on_press(move || {
                first_baseline.replace(first_writes.get_untracked());
                let old = frame.get_untracked();
                let owner = volume_owner(
                    1,
                    signal(true),
                    second_actions,
                    second_touches,
                    second_writes,
                );
                second_owner.replace(Some(owner));
                first_owner.dispose();
                let current = frame.get_untracked();
                assert_ne!(current.mount, old.mount);
                assert!(!send_volume(&old, 77.0));
                assert!(!send_frame(&old, pause_action(&old)));
                assert_eq!(first_actions.get_untracked(), 0);
                assert_eq!(first_touches.get_untracked(), 0);
                assert!(send_frame(&current, pause_action(&current)));
                assert_eq!(second_actions.get_untracked(), 1);
                assert_eq!(second_touches.get_untracked(), 1);
                late.set(true);
                phase.set("replacement mounted");
            }))
            .child(button("dispose").on_press(move || {
                let current = frame.get_untracked();
                second_owner.replace(None).unwrap().dispose();
                assert!(!send_volume(&current, 42.0));
                assert_eq!(level.get_untracked(), 0);
                assert!(!send_frame(&current, pause_action(&current)));
                assert_eq!(second_actions.get_untracked(), 1);
                assert_eq!(second_touches.get_untracked(), 1);
                assert!(!frame.get_untracked().open);
                late_mount.set(current.mount);
                phase.set("disposed");
            }))
    }

    fn touch_volume(app: &mut crate::test_support::headless::Headless, slider: &str) {
        use nsh_testing::{TouchAction, TouchPointer};
        // The slider's full-size overlay owns the touch listener, not the
        // labelled outer view or the narrow fill track.
        let id = app.screen().id(slider).unwrap();
        let nodes = app.screen().layout_nodes();
        let outer = nodes.iter().find(|node| node.id == id).unwrap();
        let overlay = nodes
            .iter()
            .find(|node| node.parent == id && node.bounds.size == outer.bounds.size)
            .unwrap();
        app.touch(&[TouchPointer::new(
            1,
            vec![
                TouchAction::Down {
                    target: format!("view:{}", overlay.id),
                    position: None,
                },
                TouchAction::Up,
            ],
        )])
        .unwrap();
    }

    #[test]
    fn mounted_volume_fences_hidden_replaced_and_retired_sessions() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<VolumeLifecycleProbe>()),
        )
        .unwrap();
        let current = "id:current-host >> id:play-bar-volume";
        let old = "id:old-host >> id:play-bar-volume";
        let late = "id:late-host >> id:play-bar-volume";
        app.wait_for(current).unwrap();
        app.wait_for(old).unwrap();
        app.wait_for("id:wrong-surface").unwrap();
        touch_volume(&mut app, current);
        app.wait_for("text:first volume used").unwrap();
        app.press("id:reject-omitted").unwrap();
        app.wait_for("text:omitted rejected").unwrap();
        app.press("id:hide").unwrap();
        app.wait_for("text:hidden").unwrap();
        app.wait_for_gone(current, std::time::Duration::from_secs(2))
            .unwrap();
        app.wait_for("id:late-host").unwrap();
        assert_eq!(app.screen().count(late).unwrap(), 0);
        touch_volume(&mut app, old);
        app.press("id:check-stale").unwrap();
        app.wait_for("text:stale touch rejected").unwrap();
        app.press("id:show").unwrap();
        app.wait_for(current).unwrap();
        touch_volume(&mut app, current);
        app.press("id:check-restored").unwrap();
        app.wait_for("text:restored touch accepted").unwrap();
        app.press("id:replace").unwrap();
        app.wait_for("text:replacement mounted").unwrap();
        app.wait_for(current).unwrap();
        app.wait_for("id:late-host").unwrap();
        assert_eq!(app.screen().count(late).unwrap(), 0);
        assert_eq!(
            app.screen()
                .count("id:wrong-surface >> id:play-bar-volume")
                .unwrap(),
            0
        );
        touch_volume(&mut app, old);
        app.press("id:check-stale").unwrap();
        app.wait_for("text:stale touch rejected").unwrap();
        touch_volume(&mut app, current);
        app.wait_for("text:second volume used").unwrap();
        app.press("id:dispose").unwrap();
        app.wait_for("text:disposed").unwrap();
        app.wait_for_gone(current, std::time::Duration::from_secs(2))
            .unwrap();
        assert_eq!(app.screen().count(late).unwrap(), 0);
    }

    #[derive(Clone, Copy)]
    enum CastReplay {
        Replacement,
        LocalRoundTrip,
        Reconnect,
    }

    fn cast_transition_probe(replay: CastReplay) {
        use crate::stores::cast::with_session;
        use crate::stores::fakes::cast::sample_receiver;
        use iptv_core::cast::Command;

        with_session(move |session, reset_plan| {
            let ui = session.ui;
            let main = crate::root::player::player(ui).main();
            main.token.set(42);
            crate::root::player::command(
                ui,
                crate::root::player::PlayerCommand::SetPlaying(Some(0)),
            );
            let play_bar = crate::root::play_bar::build_play_bar_store(ui, Instant::now());
            let target = play_bar.hooks().action_target;
            let cast = session.store;
            let local_calls = Rc::new(RefCell::new(Vec::new()));
            let local_log = local_calls.clone();
            let (owner, frame) = ui.run(|| {
                nsh_core::element::create_root(|| {
                    crate::kit::viewport::provide(Size::new(px(480.0), px(720.0)));
                    let store = PlayBarStore::new(
                        FakePlayBarPort {
                            state: Rc::new(FakePlayBarState::default()),
                        },
                        PlayBarHooks {
                            action_target: target,
                            cast_paused_intent: Rc::new(move || cast.paused_intent().is_some()),
                            cast_destination: Rc::new(move |button| cast.destination(button)),
                            control_enabled: Rc::new(move |control| match control {
                                Control::PlayPause => cast.supports(Command::Pause),
                                Control::Mute => cast.supports(Command::ToggleMute),
                                _ => true,
                            }),
                            activate: Rc::new(move |control, _| {
                                let local = match control {
                                    Control::PlayPause => {
                                        crate::wiring::cast_playback::CastPlayback::new(cast)
                                            .route_pause(None, || false, || false)
                                            .is_some()
                                    }
                                    Control::Mute => !cast.volume(Command::ToggleMute),
                                    _ => unreachable!(),
                                };
                                if local {
                                    local_log.borrow_mut().push(control);
                                }
                            }),
                            ..hooks()
                        },
                    );
                    let kit = Kit::new(
                        ThemeFacts::new(signal(crate::theme::Theme::default())),
                        InputFacts::new(signal(crate::Input::Pointer)),
                    );
                    let model = Model::mount(
                        store,
                        kit,
                        TouchHook::new(|| {}),
                        computed(|| Arrangement {
                            row: vec![Control::Mute, Control::PlayPause, Control::More],
                            more: vec![Control::Cast],
                            label_live_games: false,
                        }),
                        computed(|| true),
                    );
                    bind(0, model);
                    Sessions::<Model>::frame(0)
                })
            });
            let (secondary_owner, secondary_target) = ui.run(|| {
                nsh_core::element::create_root(|| {
                    let (player, _) = crate::root::player::build_secondary_player_store(ui, 2);
                    crate::stores::window::FixtureStores::default()
                        .with(player)
                        .with(cast)
                        .provide();
                    let bar = crate::root::play_bar::build_play_bar_store(
                        Owner::current(),
                        Instant::now(),
                    );
                    let target = bar.hooks().action_target;
                    computed(move || target().unwrap())
                })
            });
            let secondary_local = secondary_target.get();
            let first = frame.get();
            let action = |id: &str| {
                first
                    .groups
                    .iter()
                    .flat_map(|g| &g.items)
                    .find(|item| item.id == id)
                    .unwrap()
                    .action
            };
            let pause = action("play-bar-play-pause");
            let mute = action("play-bar-mute");
            let send = |f: &PlayBarFrame, action| {
                Sessions::<Model>::send(
                    Stamp {
                        surface: f.surface,
                        mount: f.mount,
                        version: f.version,
                    },
                    |p| p.resolve(action),
                )
            };
            let a = sample_receiver("generated-a", "Generated receiver A");
            let b = sample_receiver("generated-b", "Generated receiver B");
            let connect = |receiver| {
                reset_plan();
                session.connect_network(receiver);
            };
            let stale = |old: &PlayBarFrame| {
                let before_remote = session.port.state.commands.borrow().len();
                let before_local = local_calls.borrow().len();
                assert!(
                    !send(old, pause),
                    "stale Play/Pause reached a new transport target"
                );
                assert!(
                    !send(old, mute),
                    "stale Mute reached a new transport target"
                );
                session.tasks.poll();
                assert_eq!(session.port.state.commands.borrow().len(), before_remote);
                assert_eq!(local_calls.borrow().len(), before_local);
                let fresh = frame.get();
                assert!(fresh.version > old.version);
                assert_eq!(fresh.mount, old.mount);
                assert_eq!(fresh.groups, old.groups);
                assert_eq!(main.token.get(), 42);
                assert_eq!(secondary_target.get(), secondary_local);
                fresh
            };

            match replay {
                CastReplay::Replacement => {
                    connect(a);
                    let cast_a = frame.get();
                    // Replacement retires A inside the CastStore. No frame
                    // observes that intermediate local state.
                    batch(|| connect(b));
                    let cast_b = stale(&cast_a);
                    assert!(send(&cast_b, mute));
                    session.tasks.poll();
                    assert_eq!(
                        session.port.state.commands.borrow().last(),
                        Some(&Command::ToggleMute)
                    );
                    // An unadmitted receiver must not retire B's target.
                    // The fake refuses network preparation unless a reply is supplied.
                    reset_plan();
                    session
                        .store
                        .select(sample_receiver("refused", "Refused receiver"));
                    session.tasks.poll();
                    assert!(session.store.transport().remote);
                    assert!(!session.store.is_busy());
                    assert_eq!(frame.get().version, cast_b.version);
                    assert!(send(&cast_b, mute));
                    session.tasks.poll();
                    assert_eq!(
                        session.port.state.commands.borrow().last(),
                        Some(&Command::ToggleMute)
                    );
                    let before_disconnect = frame.get();
                    session.disconnect_network();
                    let returned = stale(&before_disconnect);
                    assert!(send(&returned, pause));
                    assert_eq!(local_calls.borrow().as_slice(), &[Control::PlayPause]);
                }
                CastReplay::LocalRoundTrip => {
                    // No frame read while A connects and disconnects. The
                    // old local command must retire despite equal paint.
                    batch(|| {
                        connect(a.clone());
                        session.disconnect_network();
                    });
                    let local = stale(&first);
                    // Dispatch may itself observe a completed transition before
                    // the reactive batch flushes.
                    let local = batch(|| {
                        connect(a);
                        session.disconnect_network();
                        stale(&local)
                    });
                    assert!(send(&local, mute));
                    assert_eq!(local_calls.borrow().as_slice(), &[Control::Mute]);
                }
                CastReplay::Reconnect => {
                    connect(a.clone());
                    let cast_a = frame.get();
                    batch(|| {
                        session.disconnect_network();
                        connect(a);
                    });
                    let reconnected = stale(&cast_a);
                    assert!(send(&reconnected, pause));
                    session.tasks.poll();
                    assert_eq!(
                        session.port.state.commands.borrow().last(),
                        Some(&Command::Pause)
                    );
                    assert!(local_calls.borrow().is_empty());
                }
            }
            secondary_owner.dispose();
            owner.dispose();
            ui.dispose();
        });
    }

    #[test]
    fn cast_replacement_retires_stamped_transport_commands_without_repainting() {
        cast_transition_probe(CastReplay::Replacement);
    }

    #[test]
    fn unobserved_local_cast_local_round_trip_retires_stamped_transport_commands() {
        cast_transition_probe(CastReplay::LocalRoundTrip);
    }

    #[test]
    fn unobserved_cast_disconnect_reconnect_retires_stamped_transport_commands() {
        cast_transition_probe(CastReplay::Reconnect);
    }
}
