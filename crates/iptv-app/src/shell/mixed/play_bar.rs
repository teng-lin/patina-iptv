//! Versioned ordinary Play Bar slots. The slider's native view is placed
//! inside the TSX group at its native layout position.
use super::session::{Panel, Sessions, Stamp};
use crate::playback::play_bar::mixed::{Model, PlayBarFrame, Projection};
use nsh_core::prelude::*;
use std::rc::Rc;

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

type VolumeFactory = Rc<dyn Fn() -> AnyElement>;
#[derive(Clone, Default)]
struct NativeVolumes([Option<VolumeFactory>; crate::playback::player::SURFACES]);

pub(crate) fn bind(surface: usize, model: Model, volume: VolumeFactory) {
    let volumes = global::<NativeVolumes>();
    if surface >= crate::playback::player::SURFACES {
        return;
    }
    volumes.update(|slots| slots.0[surface] = Some(Rc::clone(&volume)));
    cleanup(move || {
        volumes.update(|slots| {
            if slots.0[surface]
                .as_ref()
                .is_some_and(|current| Rc::ptr_eq(current, &volume))
            {
                slots.0[surface] = None;
            }
        });
    });
    // The feature model owns pointer notification so zap shortcuts keep
    // their existing special touch behavior.
    Sessions::bind(surface, model, None);
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativePlayBarVolumeProps {
    pub surface: Prop<u32>,
}

#[component]
pub fn NativePlayBarVolume(props: NativePlayBarVolumeProps) -> impl IntoElement {
    let render = global::<NativeVolumes>().with_untracked(|slots| {
        slots
            .0
            .get(props.surface.get_untracked() as usize)
            .and_then(Clone::clone)
    });
    render.map_or_else(|| view().into_element(), |factory| factory())
}

#[module]
pub struct PlayBarPilot;
#[module]
impl PlayBarPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PlayBarFrame> {
        Sessions::<Model>::frame(surface)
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
    use crate::stores::{
        fakes::play_bar::{FakePlayBarPort, FakePlayBarState, hooks},
        play_bar::{ActionTarget, PlayBarHooks, PlayBarStore},
    };
    use iptv_presentation::play_bar::{Control, layout::Arrangement};
    use std::{
        cell::{Cell, RefCell},
        time::Instant,
    };

    #[component]
    fn ProgressProbe() -> impl IntoElement {
        let (root, (token, paused, elapsed, covered, shown, busy, overflow, calls, touches)) =
            nsh_core::element::create_root(|| {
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
                        seek_elapsed: Rc::new(move || Some((elapsed.get(), 1000))),
                        play_again: Rc::new(move || {
                            let _ = elapsed.get();
                            false
                        }),
                        cast_paused: Rc::new(move || paused.get()),
                        cast_paused_intent: Rc::new(move || busy.get()),
                        layer_accessibility_hidden: Rc::new(move || covered.get()),
                        activate: Rc::new(move |control, _| {
                            action_calls.borrow_mut().push(control)
                        }),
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
                bind(2, model, Rc::new(|| view().into_element()));
                (
                    token, paused, elapsed, covered, shown, busy, overflow, calls, touches,
                )
            });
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
        let start = Instant::now();
        for tick in 1..=1000 {
            elapsed.set(tick);
            assert_eq!(frame.get().version, first.version);
        }
        eprintln!(
            "PLAYBAR_PROBE 1000 simulated elapsed updates: {:?}, zero extra frame revisions",
            start.elapsed()
        );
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
                    bind(0, model, Rc::new(|| view().into_element()));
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
