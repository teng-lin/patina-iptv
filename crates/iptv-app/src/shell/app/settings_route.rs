//! Select the Settings renderer, fence its mount lifetime, and gate input
//! behind the same route decision when an embedded renderer is unavailable.
use super::*;

use crate::screens::settings_view::SettingsRoute;

// The handle and the active renderer are both part of the mount identity.
// Replacing either retires the previous session. A steady route leaves
// the current editor and its focus alone.
fn resolve_route(surface: usize, embedded: bool) -> SettingsRoute {
    match crate::mixed::tracked_settings_renderer(surface) {
        Some(prop) => match prop.get() {
            Some(renderer) => SettingsRoute::Js { prop, renderer },
            None if embedded => SettingsRoute::Unavailable,
            None => SettingsRoute::Native,
        },
        None if embedded => SettingsRoute::Unavailable,
        None => SettingsRoute::Native,
    }
}

fn settings_route(surface: usize, embedded: bool) -> Memo<SettingsRoute> {
    computed(move || resolve_route(surface, embedded))
}

// A missing Settings screen is modal. A missing VPN banner only owns
// navigation between its buttons and activation. Preserve other player keys.
pub(super) fn intercept_unavailable(
    surface: usize,
    embedded: bool,
    store: &crate::stores::settings_screen::SettingsStore,
    action: iptv_nav::Action,
) -> bool {
    use iptv_nav::Action;
    if !embedded {
        return false;
    }
    untracked(|| {
        if resolve_route(surface, embedded) != SettingsRoute::Unavailable {
            return false;
        }
        if !store.is_open() {
            return matches!(
                action,
                Action::MoveLeft | Action::MoveRight | Action::Select
            ) && store.vpn_overlay().1.is_some();
        }
        if settings_view::is_native_device_dialog(store) {
            return false;
        }
        if action == Action::Back {
            store.close();
        }
        true
    })
}

/// Previews can require the embedded renderer even in a developer build.
pub(crate) fn mixed_settings_layer_with_policy(
    surface: usize,
    embedded: bool,
    covered: impl Fn() -> bool + Copy + 'static,
    store: crate::stores::settings_screen::SettingsStore,
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
) -> impl IntoElement {
    let route = settings_route(surface, embedded);
    // The keys may only go to a control this window's renderer really shows.
    effect(move || {
        let shown = matches!(route.get(), SettingsRoute::Js { .. })
            && crate::mixed::shows_ui_updates(surface);
        let guides =
            matches!(route.get(), SettingsRoute::Js { .. }) && crate::mixed::shows_guides(surface);
        untracked(|| {
            store.show_updates(shown);
            store.show_guides(guides);
        });
    });
    let mixed = move || {
        settings_view::mixed_layer(
            surface,
            move || route.get(),
            move |model| crate::mixed::bind(surface, model, touch),
            covered,
            store,
            kit,
            touch,
        )
    };

    // The native layer also owns alerts that can outlive the screen.
    // Keep it mounted across close, while strict hosts omit it entirely.
    #[cfg(not(patina_embedded_ui))]
    {
        let native = computed(move || route.get() == SettingsRoute::Native);
        when(
            move || native.get(),
            move || settings_view::layer(store, kit, touch, covered),
        )
        .otherwise(mixed)
        .into_element()
    }
    #[cfg(patina_embedded_ui)]
    mixed()
}

pub(super) fn mixed_settings_layer(
    surface: usize,
    covered: impl Fn() -> bool + Copy + 'static,
    store: crate::stores::settings_screen::SettingsStore,
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
) -> impl IntoElement {
    mixed_settings_layer_with_policy(
        surface,
        cfg!(patina_embedded_ui),
        covered,
        store,
        kit,
        touch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Arc;

    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::screens::settings_view::SettingsSurface;
    use crate::stores::fakes::settings as fake_settings;
    use crate::stores::settings_screen::{EditorAction, RowId, SettingsStore, VpnAction};
    use crate::test_support::headless::Headless;
    use iptv_core::vpn::VpnState;
    use iptv_presentation::settings::screen::Offer;
    use iptv_settings::Settings;

    fn stub_renderer(tag: &'static str) -> Renderer<SettingsSurface> {
        Renderer::new(move |surface: &SettingsSurface| {
            view()
                .test_id(&format!("{tag}-{}", surface.surface))
                .flex_1()
                .child(text(format!("{tag}:{}", surface.surface)))
                .into_element()
        })
    }

    struct LocalTaskPort;

    impl crate::stores::ports::TaskPort for LocalTaskPort {
        fn spawn(&self, task: crate::stores::ports::BoxFuture<()>) {
            drop(nsh_core::prelude::spawn(task));
        }
    }

    fn store_with_port() -> (SettingsStore, fake_settings::FakeSettingsPort) {
        let port = fake_settings::FakeSettingsPort::new(signal(Arc::new(Settings::default())));
        port.offered
            .with(|o| o.push(("general.udp_proxy", Offer::Advanced)));
        let store = SettingsStore::new(
            port,
            LocalTaskPort,
            LiveNoticePort,
            LiveKeyboardPort,
            fake_settings::hooks(),
        );
        (store, port)
    }

    fn open_store() -> SettingsStore {
        let (store, _) = store_with_port();
        store.open();
        store
    }

    fn open_udp_proxy_editor(store: SettingsStore) {
        let adv = store
            .pages_view()
            .0
            .iter()
            .position(|p| p.key == "advanced")
            .unwrap();
        store.tap_page(adv);
        let row = store
            .rows_view()
            .into_iter()
            .find(|r| r.id == Some(RowId::Key("general.udp_proxy")))
            .unwrap();
        store.press_row(&row, None);
    }

    #[test]
    fn settings_route_tracks_prop_and_renderer_identity() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            global::<Option<crate::mixed::MixedRootProps>>().set(None);
            let route0 = settings_route(0, false);
            let route1 = settings_route(1, false);
            let route_emb = settings_route(0, true);
            let route_oob = settings_route(player::SURFACES, false);
            assert_eq!(route0.get(), SettingsRoute::Native);
            assert_eq!(route1.get(), SettingsRoute::Native);
            assert_eq!(route_emb.get(), SettingsRoute::Unavailable);
            assert_eq!(route_oob.get(), SettingsRoute::Native);

            let render_sig = signal(None::<Renderer<SettingsSurface>>);
            let primary_only_sig = signal(Some(false));
            let prop_a = Prop::from(render_sig);
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: prop_a,
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            assert_eq!(route0.get(), SettingsRoute::Native);
            assert_eq!(route1.get(), SettingsRoute::Native);
            assert_eq!(route_emb.get(), SettingsRoute::Unavailable);
            assert_eq!(route_oob.get(), SettingsRoute::Native);

            let r_a = stub_renderer("tsx-a");
            let r_b = stub_renderer("tsx-b");
            render_sig.set(Some(r_a.clone()));
            assert_eq!(
                route0.get(),
                SettingsRoute::Js {
                    prop: prop_a,
                    renderer: r_a.clone(),
                }
            );
            assert_eq!(
                route1.get(),
                SettingsRoute::Js {
                    prop: prop_a,
                    renderer: r_a.clone(),
                }
            );
            assert_eq!(
                route_emb.get(),
                SettingsRoute::Js {
                    prop: prop_a,
                    renderer: r_a.clone(),
                }
            );
            assert_eq!(route_oob.get(), SettingsRoute::Native);

            primary_only_sig.set(Some(true));
            assert_eq!(
                route0.get(),
                SettingsRoute::Js {
                    prop: prop_a,
                    renderer: r_a.clone(),
                }
            );
            assert_eq!(route1.get(), SettingsRoute::Native);

            render_sig.set(Some(r_b.clone()));
            assert_eq!(
                route0.get(),
                SettingsRoute::Js {
                    prop: prop_a,
                    renderer: r_b.clone(),
                }
            );

            // Replacing the Prop handle with the same Renderer also changes route identity.
            let prop_b = Prop::from(signal(Some(r_b.clone())));
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: prop_b,
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            assert_eq!(
                route0.get(),
                SettingsRoute::Js {
                    prop: prop_b,
                    renderer: r_b,
                }
            );
            assert_eq!(route1.get(), SettingsRoute::Native);

            render_sig.set(None);
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: prop_a,
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            assert_eq!(route0.get(), SettingsRoute::Native);
            assert_eq!(route1.get(), SettingsRoute::Native);
            assert_eq!(route_emb.get(), SettingsRoute::Unavailable);

            global::<Option<crate::mixed::MixedRootProps>>().set(None);
            assert_eq!(route0.get(), SettingsRoute::Native);
            assert_eq!(route_emb.get(), SettingsRoute::Unavailable);
        });
        owner.dispose();
    }

    #[test]
    fn mixed_settings_layer_routes_retires_sessions_and_handles_embedded_loss() {
        const GONE: Duration = Duration::from_secs(3);

        #[component]
        fn RouteFixture() -> impl IntoElement {
            let render_sig = signal(None::<Renderer<SettingsSurface>>);
            let primary_only_sig = signal(Some(false));
            let mount_count = Rc::new(Cell::new(0u32));
            let r_a = {
                let mount_count = Rc::clone(&mount_count);
                Renderer::new(move |surface: &SettingsSurface| {
                    if surface.surface == 0 {
                        mount_count.set(mount_count.get() + 1);
                    }
                    view()
                        .test_id(&format!("tsx-route-a-{}", surface.surface))
                        .flex_1()
                        .child(text(format!(
                            "tsx-a:{}:mounts={}",
                            surface.surface,
                            mount_count.get()
                        )))
                        .into_element()
                })
            };
            let r_b = stub_renderer("tsx-route-b");
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: Prop::from(render_sig),
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            cleanup(|| global::<Option<crate::mixed::MixedRootProps>>().set(None));

            let (store0, store1, embedded_store) = (open_store(), open_store(), open_store());
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});
            let text_ok = signal("unset".to_owned());

            let btn =
                |id: &'static str, action: Box<dyn Fn()>| text(id).test_id(id).on_press(action);
            view()
                .flex_1()
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .gap(px(4.0))
                        .child(btn(
                            "btn-a",
                            Box::new(move || render_sig.set(Some(r_a.clone()))),
                        ))
                        .child(btn(
                            "btn-b",
                            Box::new(move || render_sig.set(Some(r_b.clone()))),
                        ))
                        .child(btn("btn-drop", Box::new(move || render_sig.set(None))))
                        .child(btn(
                            "btn-primary-on",
                            Box::new(move || primary_only_sig.set(Some(true))),
                        ))
                        .child(btn(
                            "btn-primary-off",
                            Box::new(move || primary_only_sig.set(Some(false))),
                        ))
                        .child(btn(
                            "btn-text",
                            Box::new(move || open_udp_proxy_editor(store0)),
                        ))
                        .child(btn(
                            "btn-close-emb",
                            Box::new(move || embedded_store.close()),
                        ))
                        .child(btn("btn-open-emb", Box::new(move || embedded_store.open())))
                        .child(btn(
                            "btn-probe",
                            Box::new(move || {
                                text_ok.set(format!(
                                    "ok0={}:blocked2={}",
                                    crate::mixed::forward_text_ok(0),
                                    intercept_unavailable(
                                        2,
                                        true,
                                        &embedded_store,
                                        iptv_nav::Action::Select
                                    )
                                ));
                            }),
                        ))
                        .child(view().test_id("probe").child(text(move || text_ok.get()))),
                )
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .child(view().flex_1().test_id("s0").child(mixed_settings_layer(
                            0,
                            || false,
                            store0,
                            kit,
                            touch,
                        )))
                        .child(view().flex_1().test_id("s1").child(mixed_settings_layer(
                            1,
                            || false,
                            store1,
                            kit,
                            touch,
                        )))
                        .child(view().flex_1().test_id("emb0").child(
                            mixed_settings_layer_with_policy(
                                2,
                                true,
                                || false,
                                embedded_store,
                                kit,
                                touch,
                            ),
                        )),
                )
        }

        let config = nsh_engine::EngineConfig {
            viewport: Size::new(px(1280.0), px(720.0)),
            ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<RouteFixture>())
        };
        let mut app = Headless::start_controlled(config).unwrap();

        // s0 and s1 follow the build policy. Surface 2 always requires a renderer.
        let (missing_primary, missing_peer, missing_editor) = if cfg!(patina_embedded_ui) {
            (
                "id:s0 >> id:renderer-unavailable",
                "id:s1 >> id:renderer-unavailable",
                "id:s0 >> id:renderer-unavailable",
            )
        } else {
            (
                "id:s0 >> id:settings-content",
                "id:s1 >> id:settings-content",
                "id:s0 >> id:settings-editor",
            )
        };
        app.wait_for(missing_primary).unwrap();
        app.wait_for(missing_peer).unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=false:blocked2=true")
            .unwrap();

        // Delayed arrival mounts TSX on all surfaces; steady-state text editor open does not churn.
        app.press("id:btn-a").unwrap();
        app.wait_for("id:s0 >> id:tsx-route-a-0 >> text:tsx-a:0:mounts=1")
            .unwrap();
        app.wait_for("id:s1 >> id:tsx-route-a-1").unwrap();
        app.wait_for("id:emb0 >> id:tsx-route-a-2").unwrap();
        app.press("id:btn-text").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=true:blocked2=false")
            .unwrap();
        app.wait_for("id:s0 >> id:tsx-route-a-0 >> text:tsx-a:0:mounts=1")
            .unwrap();

        // Primary-only isolates both peers without remounting the primary.
        app.press("id:btn-primary-on").unwrap();
        app.wait_for(missing_peer).unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable").unwrap();
        app.wait_for("id:s0 >> id:tsx-route-a-0 >> text:tsx-a:0:mounts=1")
            .unwrap();

        // Re-enable peers and replace renderer A -> B.
        app.press("id:btn-primary-off").unwrap();
        app.press("id:btn-b").unwrap();
        app.wait_for("id:s0 >> id:tsx-route-b-0").unwrap();
        app.wait_for("id:s1 >> id:tsx-route-b-1").unwrap();
        app.wait_for("id:emb0 >> id:tsx-route-b-2").unwrap();
        app.wait_for_gone("id:s0 >> id:tsx-route-a-0", GONE)
            .unwrap();

        // Losing the renderer retires the text session. Only developer builds
        // can continue editing in the native view.
        app.press("id:btn-drop").unwrap();
        app.wait_for(missing_editor).unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable >> text:/interface is incomplete/")
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=false:blocked2=true")
            .unwrap();

        // Closing embedded Settings hides the alert; reopening shows it; restoring r_b recovers.
        app.press("id:btn-close-emb").unwrap();
        app.wait_for_gone("id:emb0 >> id:renderer-unavailable", GONE)
            .unwrap();
        app.press("id:btn-open-emb").unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable").unwrap();
        app.press("id:btn-b").unwrap();
        app.wait_for("id:emb0 >> id:tsx-route-b-2").unwrap();
        app.wait_for_gone("id:emb0 >> id:renderer-unavailable", GONE)
            .unwrap();
    }

    #[test]
    fn embedded_loss_fences_input_preserves_device_dialog_and_backs_out_safely() {
        const GONE: Duration = Duration::from_secs(3);

        #[component]
        fn DeviceAndBackFixture() -> impl IntoElement {
            let r_a = stub_renderer("tsx-dev-a");
            let r_b = stub_renderer("tsx-dev-b");
            let render_sig = signal(Some(r_a.clone()));
            let covered = signal(false);
            let probe = signal("unset".to_owned());
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: Prop::from(render_sig),
                    ..Default::default()
                },
            ));
            cleanup(|| global::<Option<crate::mixed::MixedRootProps>>().set(None));

            let (store, port) = store_with_port();
            let handoff_senders = stored(Vec::new());
            port.vpn_script.with(|slot| {
                *slot = Some(Rc::new(move |cmd| {
                    if !matches!(cmd, crate::host::vpn::VpnCommand::StartPhoneHandoff) {
                        return None;
                    }
                    let (in_tx, in_rx) = futures_channel::mpsc::unbounded();
                    let (exp_tx, exp_rx) = futures_channel::oneshot::channel();
                    handoff_senders.with(|v| v.push((in_tx, exp_tx)));
                    let session = crate::host::vpn_handoff::HandoffSession::for_test(in_rx, exp_rx);
                    Some(Box::pin(async move {
                        crate::host::vpn::VpnReply::Handoff(Some(session))
                    }))
                }));
            });
            store.open();
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});

            let update_probe = move || {
                probe.set(format!(
                    "open={}:dialog={}:blocked={}",
                    store.is_open(),
                    settings_view::is_native_device_dialog(&store),
                    intercept_unavailable(0, true, &store, iptv_nav::Action::Select),
                ));
            };
            let btn =
                |id: &'static str, action: Box<dyn Fn()>| text(id).test_id(id).on_press(action);
            view()
                .flex_1()
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .gap(px(4.0))
                        .child(btn("btn-drop", Box::new(move || render_sig.set(None))))
                        .child(btn(
                            "btn-restore",
                            Box::new(move || render_sig.set(Some(r_b.clone()))),
                        ))
                        .child(btn("btn-open", Box::new(move || store.open())))
                        .child(btn(
                            "btn-editor",
                            Box::new(move || open_udp_proxy_editor(store)),
                        ))
                        .child(btn(
                            "btn-phone-setup",
                            Box::new(move || {
                                store
                                    .editor_action(EditorAction::Vpn(VpnAction::RestartPhoneSetup));
                            }),
                        ))
                        .child(btn(
                            "btn-back",
                            Box::new(move || {
                                if !intercept_unavailable(0, true, &store, iptv_nav::Action::Back) {
                                    store.back();
                                }
                                update_probe();
                            }),
                        ))
                        .child(btn("btn-cover-on", Box::new(move || covered.set(true))))
                        .child(btn("btn-cover-off", Box::new(move || covered.set(false))))
                        .child(btn("btn-probe", Box::new(update_probe)))
                        .child(view().test_id("probe").child(text(move || probe.get()))),
                )
                .child(
                    view()
                        .flex_1()
                        .test_id("host")
                        .child(mixed_settings_layer_with_policy(
                            0,
                            true,
                            move || covered.get(),
                            store,
                            kit,
                            touch,
                        )),
                )
        }

        let config = nsh_engine::EngineConfig {
            viewport: Size::new(px(1280.0), px(720.0)),
            ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<DeviceAndBackFixture>())
        };
        let mut app = Headless::start_controlled(config).unwrap();

        // Start with active TSX renderer and open a sub-editor.
        app.wait_for("id:host >> id:tsx-dev-a-0").unwrap();
        app.press("id:btn-editor").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=true:dialog=false:blocked=false")
            .unwrap();

        // Losing the renderer shows the alert, blocks blind input, and respects `covered`.
        app.press("id:btn-drop").unwrap();
        app.wait_for("id:host >> id:settings-screen >> id:renderer-unavailable")
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=true:dialog=false:blocked=true")
            .unwrap();
        assert!(
            app.screen()
                .accessibility(Some("id:renderer-unavailable"))
                .unwrap()
                .is_some()
        );
        app.press("id:btn-cover-on").unwrap();
        app.wait_until("covered hides alert from accessibility", GONE, |screen| {
            screen
                .accessibility(Some("id:renderer-unavailable"))
                .unwrap()
                .is_none()
        })
        .unwrap();
        app.press("id:btn-cover-off").unwrap();

        // One Back press exits Settings cleanly even though a sub-editor was open.
        app.press("id:btn-back").unwrap();
        app.wait_for("id:probe >> text:open=false:dialog=false:blocked=false")
            .unwrap();
        app.wait_for_gone("id:host >> id:settings-screen", GONE)
            .unwrap();

        // Restore renderer, reopen Settings, and open native VpnPhoneSetup dialog.
        app.press("id:btn-restore").unwrap();
        app.press("id:btn-open").unwrap();
        app.wait_for("id:host >> id:tsx-dev-b-0").unwrap();
        app.press("id:btn-phone-setup").unwrap();
        app.wait_for("id:host >> id:settings-screen >> id:vpn-phone-setup")
            .unwrap();

        // Dropping the renderer while VpnPhoneSetup is active must preserve the native dialog
        // and keep input unblocked so the user can interact or Back out normally.
        app.press("id:btn-drop").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=true:dialog=true:blocked=false")
            .unwrap();
        assert!(
            app.screen()
                .matches("id:host >> id:vpn-phone-setup")
                .unwrap()
        );
        assert!(
            !app.screen()
                .matches("id:host >> id:renderer-unavailable")
                .unwrap()
        );

        // First Back leaves the native device dialog; Settings now surfaces the alert and
        // fences input; second Back closes Settings cleanly.
        app.press("id:btn-back").unwrap();
        app.wait_for("id:probe >> text:open=true:dialog=false:blocked=true")
            .unwrap();
        app.wait_for("id:host >> id:settings-screen >> id:renderer-unavailable")
            .unwrap();
        app.press("id:btn-back").unwrap();
        app.wait_for("id:probe >> text:open=false:dialog=false:blocked=false")
            .unwrap();
        app.wait_for_gone("id:host >> id:settings-screen", GONE)
            .unwrap();
    }

    #[test]
    fn embedded_loss_handles_standalone_vpn_blocked_overlay_and_restore() {
        const GONE: Duration = Duration::from_secs(3);

        #[component]
        fn StandaloneVpnFixture() -> impl IntoElement {
            let r_a = stub_renderer("tsx-vpn-a");
            let r_b = stub_renderer("tsx-vpn-b");
            let render_sig = signal(Some(r_a.clone()));
            let covered = signal(false);
            let probe = signal("unset".to_owned());
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: Prop::from(render_sig),
                    ..Default::default()
                },
            ));
            cleanup(|| global::<Option<crate::mixed::MixedRootProps>>().set(None));

            let (store, port) = store_with_port();
            port.vpn.set(VpnState::Blocked);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(Input::Pointer)),
            );
            let touch = TouchHook::new(|| {});

            let update_probe = move || {
                for action in [iptv_nav::Action::Back, iptv_nav::Action::ShowMenu] {
                    assert!(!intercept_unavailable(0, true, &store, action));
                }
                probe.set(format!(
                    "open={}:vpn_banner={}:blocked={}",
                    store.is_open(),
                    store.vpn_overlay().1.is_some(),
                    intercept_unavailable(0, true, &store, iptv_nav::Action::Select),
                ));
            };
            let btn =
                |id: &'static str, action: Box<dyn Fn()>| text(id).test_id(id).on_press(action);
            view()
                .flex_1()
                .flex_col()
                .child(
                    view()
                        .flex_row()
                        .gap(px(4.0))
                        .child(btn("btn-drop", Box::new(move || render_sig.set(None))))
                        .child(btn(
                            "btn-restore",
                            Box::new(move || render_sig.set(Some(r_b.clone()))),
                        ))
                        .child(btn(
                            "btn-unblock",
                            Box::new(move || port.vpn.set(VpnState::default())),
                        ))
                        .child(btn("btn-cover-on", Box::new(move || covered.set(true))))
                        .child(btn("btn-cover-off", Box::new(move || covered.set(false))))
                        .child(btn("btn-probe", Box::new(update_probe)))
                        .child(view().test_id("probe").child(text(move || probe.get()))),
                )
                .child(
                    view()
                        .flex_1()
                        .test_id("host")
                        .child(mixed_settings_layer_with_policy(
                            0,
                            true,
                            move || covered.get(),
                            store,
                            kit,
                            touch,
                        )),
                )
        }

        let config = nsh_engine::EngineConfig {
            viewport: Size::new(px(1280.0), px(720.0)),
            ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<StandaloneVpnFixture>())
        };
        let mut app = Headless::start_controlled(config).unwrap();

        // Standalone VPN blocked overlay renders via TSX when available.
        app.wait_for("id:host >> id:settings-layer >> id:tsx-vpn-a-0")
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=false:vpn_banner=true:blocked=false")
            .unwrap();

        // Dropping the renderer surfaces the alert (not a silent blank), blocks blind VPN
        // banner keys, and respects `covered`.
        app.press("id:btn-drop").unwrap();
        app.wait_for("id:host >> id:settings-layer >> id:renderer-unavailable")
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=false:vpn_banner=true:blocked=true")
            .unwrap();
        app.press("id:btn-cover-on").unwrap();
        app.wait_until(
            "covered hides standalone alert from accessibility",
            GONE,
            |screen| {
                screen
                    .accessibility(Some("id:renderer-unavailable"))
                    .unwrap()
                    .is_none()
            },
        )
        .unwrap();
        app.press("id:btn-cover-off").unwrap();

        // Restoring the renderer remounts TSX cleanly and unblocks input.
        app.press("id:btn-restore").unwrap();
        app.wait_for("id:host >> id:settings-layer >> id:tsx-vpn-b-0")
            .unwrap();
        app.wait_for_gone("id:host >> id:renderer-unavailable", GONE)
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=false:vpn_banner=true:blocked=false")
            .unwrap();

        // Dropping again and clearing VPN blocked state unmounts the alert and unblocks input.
        app.press("id:btn-drop").unwrap();
        app.wait_for("id:host >> id:settings-layer >> id:renderer-unavailable")
            .unwrap();
        app.press("id:btn-unblock").unwrap();
        app.wait_for_gone("id:host >> id:settings-layer", GONE)
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:open=false:vpn_banner=false:blocked=false")
            .unwrap();
    }
}
