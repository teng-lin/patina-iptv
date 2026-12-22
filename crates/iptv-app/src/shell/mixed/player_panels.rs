//! NSH transport for a window's mounted player Info action panel and status overlay.

use crate::kit::facts::TouchHook;
use crate::playback::player_panels::pilot::{Model, PlayerPanelFrame, Projection};
pub use crate::playback::player_panels::{PlayerInfoFrame, PlayerStatusFrame};
use crate::playback::player_panels::{StatusActionIdentity, StatusActionStamp, StatusModel};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct PlayerPanelCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

#[derive(JsObject)]
pub struct PlayerStatusCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = PlayerPanelFrame;

    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Projection {
        Model::project(self)
    }

    fn frame(projection: &Projection, stamp: Stamp) -> PlayerPanelFrame {
        PlayerPanelFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

impl Panel for StatusModel {
    type Projection = Option<StatusActionIdentity>;
    type Frame = StatusActionStamp;

    fn visible(self) -> bool {
        StatusModel::action_visible(self)
    }

    fn project(self) -> Option<StatusActionIdentity> {
        StatusModel::project_action(self)
    }

    fn frame(_projection: &Option<StatusActionIdentity>, stamp: Stamp) -> StatusActionStamp {
        StatusActionStamp {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
        }
    }
}

pub(crate) fn actions(surface: usize, model: Model, touch: TouchHook) -> AnyElement {
    let native = move || model.native(touch);
    let Some(slot) = super::player_panel_slot(surface) else {
        return native();
    };
    when(
        move || slot.get().is_some(),
        move || {
            // The visible info card owns this bind, including its cleanup.
            Sessions::bind(surface, model, Some(touch));
            model.row().child(slot.place(|host| host))
        },
    )
    .otherwise(native)
    .into_element()
}

pub(crate) fn bind_status(
    surface: usize,
    model: StatusModel,
    touch: TouchHook,
) -> Memo<StatusActionStamp> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<StatusModel>::frame(surface as u32)
}

#[module]
pub struct PlayerPanelsPilot;

#[module]
impl PlayerPanelsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PlayerPanelFrame> {
        Sessions::<Model>::frame(surface)
    }

    pub fn send(command: PlayerPanelCommand, _cx: &mut ModuleCx) -> bool {
        let stamp = Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        };
        Sessions::<Model>::send(stamp, |projection| projection.resolve(command.action))
    }

    pub fn send_status(command: PlayerStatusCommand, _cx: &mut ModuleCx) -> bool {
        let stamp = Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        };
        Sessions::<StatusModel>::send(stamp, |projection| {
            projection.as_ref().and_then(StatusActionIdentity::resolve)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::playback::player_panels::mixed_status;
    use crate::stores::fakes::panels::{FakePanelsPort, FakePanelsState, hooks as fake_hooks};
    use crate::stores::panels::{MainHealthFact, PanelsStore};
    use iptv_core::playback::ErrorKind;
    use nsh_core::element::Root;
    use std::rc::Rc;

    fn send_status(stamp: StatusActionStamp) -> bool {
        Sessions::<StatusModel>::send(
            Stamp {
                surface: stamp.surface,
                mount: stamp.mount,
                version: stamp.version,
            },
            |projection| projection.as_ref().and_then(StatusActionIdentity::resolve),
        )
    }

    fn failed(kind: ErrorKind) -> MainHealthFact {
        MainHealthFact::Failed {
            kind,
            detail: "no stream".into(),
            attempts: 2,
            retrying: false,
            account_limit: None,
            try_channel: None,
            startup_channel: None,
        }
    }

    #[component]
    fn StatusOmissionAndGuardHarness() -> impl IntoElement {
        let health = signal(failed(ErrorKind::Network));
        let playing_kind = signal(crate::PlayingKind::Live { channel: 0 });
        let cast_ended = signal(false);
        let cast_inset = signal(48.0_f32);
        let keys_shown = signal(true);
        let overlay_open = signal(false);
        let play_bar_captures = signal(false);
        let game_check = signal(false);
        let identity = signal(Some((1_u64, 1_u64)));
        let retries = signal(0_u32);
        let play_agains = signal(0_u32);
        let mounted_tsx = signal(true);
        let checked = signal(false);
        let disposed_checked = signal(false);
        let saved_stamp = signal(StatusActionStamp::default());

        let mut hooks = fake_hooks();
        hooks.playing_channel = Rc::new(|| Some(0));
        hooks.playing_kind = Rc::new(move || playing_kind.get());
        hooks.main_health_status = Rc::new(move || health.get());
        hooks.keys_shown = Rc::new(move || keys_shown.get());
        hooks.any_overlay_open = Rc::new(move || overlay_open.get());
        hooks.play_bar_captures = Rc::new(move || play_bar_captures.get());
        hooks.video_rect = Rc::new(|| (0.0, 0.0, 640.0, 360.0));
        hooks.retry_playback = Rc::new(move || retries.update(|n| *n += 1));
        hooks.toggle_pause = Rc::new(move || play_agains.update(|n| *n += 1));
        let store = PanelsStore::new(
            FakePanelsPort {
                state: Rc::new(FakePanelsState::default()),
            },
            hooks,
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let touch = TouchHook::new(|| {});

        // 1. Omitted renderer (`None`) on surface 0 renders native fallback.
        let native_view = mixed_status(
            0,
            None,
            move |m| bind_status(0, m, touch),
            store,
            kit,
            touch,
            computed(move || identity.get()),
            move || game_check.get(),
            move || cast_ended.get(),
            move || cast_inset.get(),
        );

        // 2. Mounted typed renderer on surface 1 (can be disposed via `mounted_tsx`).
        let render_prop = Prop::new(Some(Renderer::new(|f: &PlayerStatusFrame| {
            assert_eq!(
                f.surface, 1,
                "peer surface key must never collapse to 0 while non-interactive"
            );
            view()
                .test_id("mounted-tsx-status")
                .child(text(f.card_title.clone().unwrap_or_default()))
                .into_element()
        })));
        let tsx_view = when(
            move || mounted_tsx.get(),
            move || {
                mixed_status(
                    1,
                    Some(render_prop),
                    move |m| bind_status(1, m, touch),
                    store,
                    kit,
                    touch,
                    computed(move || identity.get()),
                    move || game_check.get(),
                    move || cast_ended.get(),
                    move || cast_inset.get(),
                )
            },
        );

        view()
            .w(px(640.0))
            .h(px(360.0))
            .child(native_view)
            .child(tsx_view)
            .child(
                view()
                    .label("Run guard checks")
                    .w(px(200.0))
                    .h(px(36.0))
                    .on_press(move || {
                        let stamp = Sessions::<StatusModel>::frame(1);

                        // (a) Visual-only repaints (cast_ended, cast_inset, keys_shown)
                        //     must NOT bump action version or drop a valid retry click.
                        let first = stamp.get_untracked();
                        assert_ne!(first.mount, 0);
                        cast_ended.set(true);
                        cast_inset.set(72.0);
                        keys_shown.set(false);
                        assert_eq!(stamp.get_untracked(), first);
                        assert!(send_status(first));
                        assert_eq!(retries.get_untracked(), 1);

                        // (b1) HttpsDowngrade escalation retires plain retry stamp.
                        health.set(failed(ErrorKind::HttpsDowngrade));
                        let downgrade = stamp.get_untracked();
                        assert!(downgrade.version > first.version);
                        assert!(!send_status(first));
                        assert_eq!(retries.get_untracked(), 1);

                        // (b2) Session/token replacement retires previous retry stamp.
                        identity.set(Some((2, 2)));
                        let retuned = stamp.get_untracked();
                        assert!(retuned.version > downgrade.version);
                        assert!(!send_status(downgrade));
                        assert_eq!(retries.get_untracked(), 1);

                        // (c) Failed -> Waiting -> Over (CatchUp has no action) -> Over (Vod calls PlayAgain).
                        health.set(MainHealthFact::Waiting {
                            reason: iptv_presentation::playback_health::Waiting::Loading,
                            startup_channel: None,
                        });
                        assert_eq!(stamp.get_untracked().mount, 0);
                        assert!(!send_status(retuned));

                        playing_kind.set(crate::PlayingKind::CatchUp);
                        health.set(MainHealthFact::Over);
                        assert_eq!(stamp.get_untracked().mount, 0);
                        assert!(!send_status(retuned));

                        playing_kind.set(crate::PlayingKind::Vod);
                        let over_vod = stamp.get_untracked();
                        assert!(over_vod.version > retuned.version);
                        assert!(!send_status(retuned));
                        assert!(send_status(over_vod));
                        assert_eq!(play_agains.get_untracked(), 1);
                        assert_eq!(retries.get_untracked(), 1);

                        // (d1) PlayBar / overlay cover blocks and retires pre-cover stamps across round-trip.
                        play_bar_captures.set(true);
                        assert_eq!(stamp.get_untracked().mount, 0);
                        assert!(!send_status(over_vod));
                        play_bar_captures.set(false);
                        let uncovered = stamp.get_untracked();
                        assert!(uncovered.version > over_vod.version);
                        assert!(!send_status(over_vod));
                        assert!(send_status(uncovered));
                        assert_eq!(play_agains.get_untracked(), 2);

                        overlay_open.set(true);
                        assert_eq!(stamp.get_untracked().mount, 0);
                        assert!(!send_status(uncovered));
                        overlay_open.set(false);
                        let after_overlay = stamp.get_untracked();
                        assert!(after_overlay.version > uncovered.version);
                        assert!(!send_status(uncovered));

                        saved_stamp.set(after_overlay);
                        mounted_tsx.set(false);
                        checked.set(true);
                    }),
            )
            .child(
                view()
                    .label("Check disposed")
                    .w(px(200.0))
                    .h(px(36.0))
                    .on_press(move || {
                        // (d2) After mounted TSX status disposes, late commands are rejected.
                        assert!(!send_status(saved_stamp.get_untracked()));
                        assert_eq!(play_agains.get_untracked(), 2);
                        playing_kind.set(crate::PlayingKind::Live { channel: 0 });
                        health.set(failed(ErrorKind::Network));
                        disposed_checked.set(true);
                    }),
            )
            .child(when(move || checked.get(), || text("guards-verified")))
            .child(when(
                move || disposed_checked.get(),
                || text("disposal-verified"),
            ))
    }

    #[test]
    fn player_status_omission_stale_retry_covered_and_disposal_are_guarded() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<StatusOmissionAndGuardHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(360.0));
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("id:mounted-tsx-status").unwrap();
        app.press("label:Run guard checks").unwrap();
        app.wait_for("text:guards-verified").unwrap();
        app.press("label:Check disposed").unwrap();
        app.wait_for("text:disposal-verified").unwrap();
        // Omitted renderer on surface 0 keeps native fallback controls live.
        app.wait_for("id:cast-ended-status").unwrap();
        app.wait_for("id:player-retry").unwrap();
    }

    #[component]
    fn PeerWindowsZeroMountHarness() -> impl IntoElement {
        let main_health = signal(MainHealthFact::Waiting {
            reason: iptv_presentation::playback_health::Waiting::Loading,
            startup_channel: Some("Main Ch".into()),
        });
        let peer_health = signal(MainHealthFact::Waiting {
            reason: iptv_presentation::playback_health::Waiting::Loading,
            startup_channel: Some("Peer Ch".into()),
        });
        let main_retries = signal(0_u32);
        let peer_retries = signal(0_u32);
        let checked = signal(false);

        let make_store = |health: Signal<MainHealthFact>, retries: Signal<u32>| {
            let mut hooks = fake_hooks();
            hooks.playing_channel = Rc::new(|| Some(0));
            hooks.playing_kind = Rc::new(|| crate::PlayingKind::Live { channel: 0 });
            hooks.main_health_status = Rc::new(move || health.get());
            hooks.video_rect = Rc::new(|| (0.0, 0.0, 320.0, 180.0));
            hooks.retry_playback = Rc::new(move || retries.update(|n| *n += 1));
            PanelsStore::new(
                FakePanelsPort {
                    state: Rc::new(FakePanelsState::default()),
                },
                hooks,
            )
        };
        let main_store = make_store(main_health, main_retries);
        let peer_store = make_store(peer_health, peer_retries);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let touch = TouchHook::new(|| {});

        // One shared Renderer<PlayerStatusFrame> serving both windows simultaneously.
        let shared_render = Prop::new(Some(Renderer::new(|f: &PlayerStatusFrame| {
            let label = f
                .waiting
                .clone()
                .or_else(|| f.card_title.clone())
                .unwrap_or_default();
            view()
                .test_id(if f.surface == 0 {
                    "peer-surface-0"
                } else {
                    "peer-surface-1"
                })
                .child(text(format!("s{}:{label}", f.surface)))
                .into_element()
        })));

        let main_view = mixed_status(
            0,
            Some(shared_render),
            move |m| bind_status(0, m, touch),
            main_store,
            kit,
            touch,
            computed(|| Some((1_u64, 1_u64))),
            || false,
            || false,
            || 48.0,
        );
        let peer_view = mixed_status(
            1,
            Some(shared_render),
            move |m| bind_status(1, m, touch),
            peer_store,
            kit,
            touch,
            computed(|| Some((10_u64, 10_u64))),
            || false,
            || false,
            || 48.0,
        );

        view()
            .w(px(640.0))
            .h(px(360.0))
            .child(main_view)
            .child(peer_view)
            .child(
                view()
                    .label("Fail peer and verify isolation")
                    .w(px(240.0))
                    .h(px(36.0))
                    .on_press(move || {
                        // Both surfaces are at mount == 0 while Waiting.
                        assert_eq!(Sessions::<StatusModel>::frame(0).get_untracked().mount, 0);
                        assert_eq!(Sessions::<StatusModel>::frame(1).get_untracked().mount, 0);

                        // Fail only peer surface 1; surface 0 stays Waiting.
                        peer_health.set(failed(ErrorKind::Network));
                        let peer_stamp = Sessions::<StatusModel>::frame(1).get_untracked();
                        assert_eq!(peer_stamp.surface, 1);
                        assert_ne!(peer_stamp.mount, 0);

                        // Dispatching on surface 0 with peer's stamp must be rejected.
                        assert!(!send_status(StatusActionStamp {
                            surface: 0,
                            ..peer_stamp
                        }));
                        assert_eq!(main_retries.get_untracked(), 0);
                        assert_eq!(peer_retries.get_untracked(), 0);

                        // Dispatching on surface 1 invokes ONLY peer's retry.
                        assert!(send_status(peer_stamp));
                        assert_eq!(peer_retries.get_untracked(), 1);
                        assert_eq!(main_retries.get_untracked(), 0);
                        checked.set(true);
                    }),
            )
            .child(when(move || checked.get(), || text("peers-isolated")))
    }

    #[test]
    fn simultaneous_peer_windows_do_not_collide_at_zero_mount_and_dispatch_independently() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<PeerWindowsZeroMountHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(360.0));
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        // Both windows render simultaneously at mount == 0 with distinct keys & surfaces.
        app.wait_for("id:peer-surface-0").unwrap();
        app.wait_for("id:peer-surface-1").unwrap();
        app.wait_for("text:s0:Main Ch · Loading…").unwrap();
        app.wait_for("text:s1:Peer Ch · Loading…").unwrap();

        app.press("label:Fail peer and verify isolation").unwrap();
        app.wait_for("text:peers-isolated").unwrap();
    }

    #[component]
    fn OmittedRendererPropHarness() -> impl IntoElement {
        let retries = signal(0_u32);
        let mut hooks = fake_hooks();
        hooks.playing_channel = Rc::new(|| Some(0));
        hooks.playing_kind = Rc::new(|| crate::PlayingKind::Live { channel: 0 });
        hooks.main_health_status = Rc::new(|| failed(ErrorKind::Network));
        hooks.video_rect = Rc::new(|| (0.0, 0.0, 640.0, 360.0));
        hooks.retry_playback = Rc::new(move || retries.update(|n| *n += 1));
        let store = PanelsStore::new(
            FakePanelsPort {
                state: Rc::new(FakePanelsState::default()),
            },
            hooks,
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        let touch = TouchHook::new(|| {});

        // MixedRoot mounted with render_player_status omitted (`Some(Prop::new(None))`).
        let omitted_prop: Prop<Option<Renderer<PlayerStatusFrame>>> = Prop::new(None);
        view()
            .w(px(640.0))
            .h(px(360.0))
            .child(mixed_status(
                0,
                Some(omitted_prop),
                move |m| bind_status(0, m, touch),
                store,
                kit,
                touch,
                computed(|| Some((1_u64, 1_u64))),
                || false,
                || true,
                || 48.0,
            ))
            .child(text(move || format!("native-retries:{}", retries.get())))
    }

    #[test]
    fn omitted_mixed_root_renderer_prop_falls_back_to_native_controls() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<OmittedRendererPropHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(360.0));
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("id:cast-ended-status").unwrap();
        app.wait_for("id:player-retry").unwrap();
        assert!(!app.screen().matches("id:tsx-player-status").unwrap());
        app.press("id:player-retry").unwrap();
        app.wait_for("text:native-retries:1").unwrap();
    }

    #[test]
    fn queued_press_survives_pointer_repaint_but_rejects_retune_and_cover() {
        use crate::kit::facts::SettingsFacts;
        use crate::stores::chrome::{ChromeCommand, ChromeHooks, ChromeStore};
        use crate::stores::panels::{PanelCommand, PanelsHooks};
        use iptv_presentation::capabilities::{MultiviewOffer, Reason};
        use iptv_presentation::panels::{CONTROLS, Control, QUICK_ACTIONS, QuickAction};
        use std::cell::Cell;

        #[component]
        fn Probe() -> impl IntoElement {
            let presses = Rc::new(Cell::new(0));
            let log = Rc::clone(&presses);
            let last_action = Rc::new(Cell::new(None));
            let last = Rc::clone(&last_action);
            let available = signal(true);
            let chrome = ChromeStore::new(SettingsFacts::new(signal(0)), ChromeHooks::default());
            chrome.apply(ChromeCommand::SetInput(crate::Input::Keys));
            let panels = PanelsStore::new(
                FakePanelsPort {
                    state: Rc::new(FakePanelsState::default()),
                },
                PanelsHooks {
                    keys_shown: Rc::new(move || chrome.keys_shown()),
                    press_quick: Rc::new(move |action| {
                        last.set(Some(action));
                        log.set(log.get() + 1);
                    }),
                    multiview_available: Rc::new(move || available.get()),
                    multiview_offer: Rc::new(move || {
                        if available.get() {
                            MultiviewOffer::Tiles(2)
                        } else {
                            MultiviewOffer::Disabled(Reason::ConnectionLimit)
                        }
                    }),
                    ..fake_hooks()
                },
            );
            panels.command(PanelCommand::ShowCard);
            panels.command(PanelCommand::FocusQuick(0));
            let player = signal(Some((1, 10)));
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                chrome.input_facts(),
            );
            let model = Model::mount(panels, kit, computed(move || player.get()), move || {
                covered.get()
            });
            Sessions::bind(0, model, None);
            let frame = PlayerPanelsPilot::frame(0, &mut ModuleCx::default());
            let keyboard = frame.get_untracked();
            let first = keyboard
                .actions
                .iter()
                .find(|action| action.focused)
                .unwrap();
            let send_action = |old: &PlayerPanelFrame, action| {
                PlayerPanelsPilot::send(
                    PlayerPanelCommand {
                        surface: old.surface,
                        mount: old.mount,
                        version: old.version,
                        action,
                    },
                    &mut ModuleCx::default(),
                )
            };

            let send = |old: &PlayerPanelFrame| send_action(old, first.action);

            chrome.apply(ChromeCommand::PointerInput);
            let pointer = frame.get_untracked();
            assert!(pointer.actions.iter().all(|action| !action.focused));
            assert!(
                send(&keyboard),
                "pointer repaint dropped the queued Info action"
            );
            assert_eq!(presses.get(), 1);
            assert_eq!(
                (pointer.mount, pointer.version),
                (keyboard.mount, keyboard.version)
            );

            player.set(Some((2, 11)));
            let retuned = frame.get_untracked();
            assert_eq!(retuned.actions, pointer.actions);
            assert!(!send(&pointer), "retune accepted a queued Info action");
            assert!(send(&retuned));
            assert_eq!(presses.get(), 2);

            covered.set(true);
            assert!(
                !send(&retuned),
                "covered card accepted a queued Info action"
            );
            covered.set(false);
            let uncovered = frame.get_untracked();
            assert!(!send(&retuned), "uncovered card revived its retired stamp");
            assert!(send(&uncovered));
            assert_eq!(presses.get(), 3);

            let multiview = QUICK_ACTIONS
                .iter()
                .position(|action| *action == QuickAction::Multiview)
                .unwrap();
            panels.command(PanelCommand::FocusQuick(multiview));
            let previously_enabled = frame.get_untracked();
            available.set(false);
            let dimmed = frame.get_untracked();
            let action = dimmed
                .actions
                .iter()
                .find(|a| a.action == multiview as u32)
                .unwrap();
            assert!(action.disabled);
            assert_eq!(
                action.description.as_deref(),
                Some("Your provider allows one stream at a time")
            );
            assert!(!send_action(&previously_enabled, action.action));
            assert_eq!(presses.get(), 3);
            assert!(
                send_action(&dimmed, action.action),
                "denial intent must reach the live hook"
            );
            assert_eq!(last_action.get(), Some(QuickAction::Multiview));
            assert_eq!(presses.get(), 4);

            available.set(true);
            let enabled = frame.get_untracked();
            assert!(
                !enabled
                    .actions
                    .iter()
                    .find(|a| a.action == action.action)
                    .unwrap()
                    .disabled
            );
            assert!(
                !send_action(&dimmed, action.action),
                "stale availability stamp"
            );
            assert_eq!(presses.get(), 4);
            assert!(send_action(&enabled, action.action));
            assert_eq!(last_action.get(), Some(QuickAction::Multiview));
            assert_eq!(presses.get(), 5);

            let offered: Vec<_> = CONTROLS
                .into_iter()
                .filter(|control| *control != Control::Multiview)
                .collect();
            panels.offer_controls(&offered);
            let omitted = frame.get_untracked();
            assert!(!omitted.actions.iter().any(|a| a.action == action.action));
            assert!(!send_action(&omitted, action.action));
            assert_eq!(presses.get(), 5);

            view().child(text("checked panel commands"))
        }

        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>()),
        )
        .unwrap();
        app.wait_for("text:checked panel commands").unwrap();
    }

    #[test]
    fn primary_settings_only_restricts_player_status_renderer_to_surface_zero() {
        #[component]
        fn Probe() -> impl IntoElement {
            let desktop = crate::shell::mixed::MixedRootProps::default();
            global::<Option<crate::shell::mixed::MixedRootProps>>().set(Some(desktop));
            assert!(crate::shell::mixed::player_status_renderer(0).is_some());
            assert!(crate::shell::mixed::player_status_renderer(1).is_some());
            assert!(crate::shell::mixed::player_status_renderer(2).is_some());
            assert!(crate::shell::mixed::player_status_renderer(3).is_some());

            let mobile = crate::shell::mixed::MixedRootProps {
                primary_settings_only: Prop::from(Some(true)),
                ..Default::default()
            };
            global::<Option<crate::shell::mixed::MixedRootProps>>().set(Some(mobile));
            assert!(crate::shell::mixed::player_status_renderer(0).is_some());
            assert!(crate::shell::mixed::player_status_renderer(1).is_none());
            assert!(crate::shell::mixed::player_status_renderer(2).is_none());
            assert!(crate::shell::mixed::player_status_renderer(3).is_none());

            global::<Option<crate::shell::mixed::MixedRootProps>>().set(None);
            assert!(crate::shell::mixed::player_status_renderer(0).is_none());

            view().child(text("checked mobile surface zero"))
        }

        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>()),
        )
        .unwrap();
        app.wait_for("text:checked mobile surface zero").unwrap();
    }
}
