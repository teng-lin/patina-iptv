//! Select the Settings renderer and fence its mount lifetime.
use super::*;

type SettingsRendererProp = Prop<Option<Renderer<settings_view::SettingsSurface>>>;

// The handle and the active renderer are both part of the mount identity.
// Replacing either retires the previous session. A steady route leaves
// the current editor and its focus alone.
fn settings_route(
    surface: usize,
) -> Memo<
    Option<(
        SettingsRendererProp,
        Renderer<settings_view::SettingsSurface>,
    )>,
> {
    computed(move || {
        let prop = crate::mixed::tracked_settings_renderer(surface)?;
        Some((prop, prop.get()?))
    })
}

fn embedded_settings_alert(
    covered: impl Fn() -> bool + Copy + 'static,
    is_open: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    when(is_open, move || {
        view()
            .absolute()
            .inset_0()
            .test_id("settings-screen")
            .child(crate::kit::missing_renderer(covered))
    })
    .into_element()
}

fn mixed_settings_layer_with_policy<E: IntoElement>(
    surface: usize,
    embedded: bool,
    covered: impl Fn() -> bool + Copy + 'static,
    is_open: impl Fn() -> bool + Copy + 'static,
    mount: impl Fn(Option<SettingsRendererProp>) -> E + Copy + 'static,
) -> impl IntoElement {
    let route = settings_route(surface);
    dynamic(move || {
        let current = route.get();
        untracked(|| match current {
            Some((prop, _)) => mount(Some(prop)).into_element(),
            None if embedded => embedded_settings_alert(covered, is_open),
            None => mount(None).into_element(),
        })
    })
}

pub(super) fn mixed_settings_layer<E: IntoElement>(
    surface: usize,
    covered: impl Fn() -> bool + Copy + 'static,
    is_open: impl Fn() -> bool + Copy + 'static,
    mount: impl Fn(Option<SettingsRendererProp>) -> E + Copy + 'static,
) -> impl IntoElement {
    mixed_settings_layer_with_policy(surface, cfg!(patina_embedded_ui), covered, is_open, mount)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Arc;

    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::screens::settings_view::SettingsSurface;
    use crate::stores::fakes::settings as fake_settings;
    use crate::stores::settings_screen::{RowId, SettingsStore};
    use crate::test_support::headless::Headless;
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

    fn open_store() -> SettingsStore {
        let port = fake_settings::FakeSettingsPort::new(signal(Arc::new(Settings::default())));
        port.offered
            .with(|o| o.push(("general.udp_proxy", Offer::Advanced)));
        let store = SettingsStore::new(
            port,
            LiveTaskPort,
            LiveNoticePort,
            LiveKeyboardPort,
            fake_settings::hooks(),
        );
        store.open();
        store
    }

    #[test]
    fn settings_route_tracks_prop_and_renderer_identity() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            global::<Option<crate::mixed::MixedRootProps>>().set(None);
            let route0 = settings_route(0);
            let route1 = settings_route(1);
            let route_oob = settings_route(player::SURFACES);
            assert_eq!(route0.get(), None);
            assert_eq!(route1.get(), None);
            assert_eq!(route_oob.get(), None);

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
            assert_eq!(route0.get(), None);
            assert_eq!(route1.get(), None);
            assert_eq!(route_oob.get(), None);

            let r_a = stub_renderer("tsx-a");
            let r_b = stub_renderer("tsx-b");
            render_sig.set(Some(r_a.clone()));
            assert_eq!(route0.get(), Some((prop_a, r_a.clone())));
            assert_eq!(route1.get(), Some((prop_a, r_a.clone())));
            assert_eq!(route_oob.get(), None);

            primary_only_sig.set(Some(true));
            assert_eq!(route0.get(), Some((prop_a, r_a.clone())));
            assert_eq!(route1.get(), None);

            render_sig.set(Some(r_b.clone()));
            assert_eq!(route0.get(), Some((prop_a, r_b.clone())));

            // Replacing the Prop handle with the same Renderer also changes route identity.
            let prop_b = Prop::from(signal(Some(r_b.clone())));
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: prop_b,
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            assert_eq!(route0.get(), Some((prop_b, r_b)));
            assert_eq!(route1.get(), None);

            render_sig.set(None);
            global::<Option<crate::mixed::MixedRootProps>>().set(Some(
                crate::mixed::MixedRootProps {
                    render_settings: prop_a,
                    primary_settings_only: Prop::from(primary_only_sig),
                    ..Default::default()
                },
            ));
            assert_eq!(route0.get(), None);
            assert_eq!(route1.get(), None);

            global::<Option<crate::mixed::MixedRootProps>>().set(None);
            assert_eq!(route0.get(), None);
        });
        owner.dispose();
    }

    #[cfg(not(patina_embedded_ui))]
    #[test]
    fn mixed_settings_layer_routes_retires_sessions_and_handles_embedded_loss() {
        const GONE: Duration = Duration::from_secs(3);

        #[component]
        fn RouteFixture() -> impl IntoElement {
            let render_sig = signal(None::<Renderer<SettingsSurface>>);
            let primary_only_sig = signal(Some(false));
            let mount_count = Rc::new(Cell::new(0u32));
            let embedded_none_calls = signal(0u32);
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
                            Box::new(move || {
                                let adv = store0
                                    .pages_view()
                                    .0
                                    .iter()
                                    .position(|p| p.key == "advanced")
                                    .unwrap();
                                store0.tap_page(adv);
                                let row = store0
                                    .rows_view()
                                    .into_iter()
                                    .find(|r| r.id == Some(RowId::Key("general.udp_proxy")))
                                    .unwrap();
                                store0.press_row(&row, None);
                            }),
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
                                    "ok0={}:emb_none={}",
                                    crate::mixed::forward_text_ok(0),
                                    embedded_none_calls.get_untracked()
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
                            move || store0.is_open(),
                            move |render| {
                                settings_view::mixed_layer(
                                    0,
                                    render,
                                    move |m| crate::mixed::bind(0, m, touch),
                                    || false,
                                    store0,
                                    kit,
                                    touch,
                                )
                            },
                        )))
                        .child(view().flex_1().test_id("s1").child(mixed_settings_layer(
                            1,
                            || false,
                            move || store1.is_open(),
                            move |render| {
                                settings_view::mixed_layer(
                                    1,
                                    render,
                                    move |m| crate::mixed::bind(1, m, touch),
                                    || false,
                                    store1,
                                    kit,
                                    touch,
                                )
                            },
                        )))
                        .child(view().flex_1().test_id("emb0").child({
                            mixed_settings_layer_with_policy(
                                2,
                                true,
                                || false,
                                move || embedded_store.is_open(),
                                move |render| {
                                    if render.is_none() {
                                        embedded_none_calls
                                            .set(embedded_none_calls.get_untracked() + 1);
                                        return view()
                                            .test_id("emb-none-fallback")
                                            .child(text("emb-none"))
                                            .into_element();
                                    }
                                    settings_view::mixed_layer(
                                        2,
                                        render,
                                        move |m| crate::mixed::bind(2, m, touch),
                                        || false,
                                        embedded_store,
                                        kit,
                                        touch,
                                    )
                                    .into_element()
                                },
                            )
                        })),
                )
        }

        let config = nsh_engine::EngineConfig {
            viewport: Size::new(px(1280.0), px(720.0)),
            ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<RouteFixture>())
        };
        let mut app = Headless::start_controlled(config).unwrap();

        // Initial missing renderer: native fallback is available only outside embedded builds.
        app.wait_for("id:s0 >> id:settings-content").unwrap();
        app.wait_for("id:s1 >> id:settings-content").unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=false:emb_none=0")
            .unwrap();

        // Delayed arrival mounts TSX on all surfaces; steady-state text editor open does not churn.
        app.press("id:btn-a").unwrap();
        app.wait_for("id:s0 >> id:tsx-route-a-0 >> text:tsx-a:0:mounts=1")
            .unwrap();
        app.wait_for("id:s1 >> id:tsx-route-a-1").unwrap();
        app.wait_for("id:emb0 >> id:tsx-route-a-2").unwrap();
        app.press("id:btn-text").unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=true:emb_none=0")
            .unwrap();
        app.wait_for("id:s0 >> id:tsx-route-a-0 >> text:tsx-a:0:mounts=1")
            .unwrap();

        // Primary-only isolates peer surfaces (s1 native, emb0 surface 2 embedded alert on surface 2).
        app.press("id:btn-primary-on").unwrap();
        app.wait_for("id:s1 >> id:settings-content").unwrap();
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

        // Runtime drop: non-embedded retires session + falls back to native; embedded shows
        // localized incomplete-interface alert without invoking mount(None) / expect again.
        app.press("id:btn-drop").unwrap();
        app.wait_for("id:s0 >> id:settings-editor").unwrap();
        app.wait_for("id:emb0 >> id:renderer-unavailable >> text:/interface is incomplete/")
            .unwrap();
        app.press("id:btn-probe").unwrap();
        app.wait_for("id:probe >> text:ok0=false:emb_none=0")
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
}
