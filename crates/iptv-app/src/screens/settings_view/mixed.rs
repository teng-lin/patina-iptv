//! The TSX Settings host. Non-embedded builds can also boot a plain Rust App
//! with no MixedRoot, using the native Settings renderer.
use super::{device, model::Model};
use crate::kit::facts::{Kit, TouchHook};
use crate::stores::settings_screen::{EditorKind, SettingsStore};
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
pub struct SettingsSurface {
    pub surface: u32,
}

/// Active rendering route selected by the shell's Settings route owner.
/// Both the `Prop` handle and `Renderer` value are part of the mount identity
/// so replacing either retires the previous JS session.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SettingsRoute {
    Js {
        prop: Prop<Option<Renderer<SettingsSurface>>>,
        renderer: Renderer<SettingsSurface>,
    },
    Native,
    Unavailable,
}

/// Native device dialogs (`VpnPhoneSetup`, `VpnScanQr`) render in Rust and do
/// not depend on the TSX Settings renderer.
pub(crate) fn is_native_device_dialog(store: &SettingsStore) -> bool {
    matches!(
        store.vpn_overlay().0,
        Some(EditorKind::VpnPhoneSetup | EditorKind::VpnScanQr)
    )
}

fn settings_screen_shell(
    covered: impl Fn() -> bool + Copy + 'static,
    child: impl IntoElement,
) -> AnyElement {
    view()
        .absolute()
        .inset_0()
        .test_id("settings-screen")
        .accessibility_elements_hidden(covered)
        .child(child)
        .into_element()
}

// The standalone VPN banner is not a modal screen. Leave the Guide and
// player visible and keep their pointer targets reachable.
fn settings_layer_alert(covered: impl Fn() -> bool + Copy + 'static) -> AnyElement {
    view()
        .absolute()
        .left(px(20.0))
        .right(px(20.0))
        .bottom(px(24.0))
        .pointer_events(PointerEvents::None)
        .test_id("settings-layer")
        .accessibility_elements_hidden(covered)
        .child(crate::kit::renderer_alert(covered).py(px(12.0)))
        .into_element()
}

pub(crate) fn mixed_layer(
    surface: usize,
    route: impl Fn() -> SettingsRoute + Copy + 'static,
    bind: impl Fn(Model) + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    let surface_id = u32::try_from(surface).expect("surface index fits in u32");

    // Keep one model for the full opening, including trips to native device
    // dialogs. Visibility fences JS commands while a device dialog is up.
    when(
        move || store.is_open(),
        move || {
            let model = Model::mount(store).with_kit(kit).with_cover(covered);
            let kind = computed(move || match store.vpn_overlay().0 {
                Some(k @ (EditorKind::VpnPhoneSetup | EditorKind::VpnScanQr)) => Some(k),
                _ => None,
            });
            dynamic(move || {
                let editor = kind.get();
                untracked(move || match editor {
                    Some(EditorKind::VpnPhoneSetup) => {
                        settings_screen_shell(covered, device::vpn_phone_setup(store, kit, touch))
                    }
                    Some(EditorKind::VpnScanQr) => {
                        settings_screen_shell(covered, device::vpn_scan_qr(store, kit, touch))
                    }
                    _ => {
                        // Track route only outside native device dialogs so
                        // renderer loss never tears down an active QR/phone flow.
                        dynamic(move || {
                            let current = route();
                            untracked(move || match current {
                                SettingsRoute::Js { renderer, .. } => {
                                    // A return from a native dialog or a renderer
                                    // replacement gets a fresh mount, even if
                                    // every visible row is identical.
                                    bind(model);
                                    let key = format!("settings:{surface_id}");
                                    settings_screen_shell(
                                        covered,
                                        renderer
                                            .render(
                                                key,
                                                SettingsSurface {
                                                    surface: surface_id,
                                                },
                                            )
                                            .absolute()
                                            .inset_0(),
                                    )
                                }
                                SettingsRoute::Unavailable => {
                                    log::error!(
                                        "Settings renderer unavailable on surface {surface}: missing renderSettings"
                                    );
                                    settings_screen_shell(
                                        covered,
                                        crate::kit::missing_renderer(covered),
                                    )
                                }
                                SettingsRoute::Native => {
                                    #[cfg(any(test, not(patina_embedded_ui)))]
                                    {
                                        super::layer(store, kit, touch, covered).into_element()
                                    }
                                    #[cfg(all(patina_embedded_ui, not(test)))]
                                    {
                                        log::error!(
                                            "Settings renderer unavailable on surface {surface}: missing renderSettings"
                                        );
                                        settings_screen_shell(
                                            covered,
                                            crate::kit::missing_renderer(covered),
                                        )
                                    }
                                }
                            })
                        })
                        .into_element()
                    }
                })
            })
        },
    )
    .otherwise(move || {
        when(
            move || !store.is_open() && store.vpn_overlay().1.is_some(),
            move || {
                dynamic(move || {
                    let current = route();
                    untracked(move || match current {
                        SettingsRoute::Js { renderer, .. } => {
                            bind(Model::mount(store).with_kit(kit).with_cover(covered));
                            let key = format!("settings-vpn:{surface_id}");
                            view()
                                .absolute()
                                .inset_0()
                                .pointer_events(PointerEvents::BoxNone)
                                .test_id("settings-layer")
                                .accessibility_elements_hidden(covered)
                                .child(
                                    renderer
                                        .render(
                                            key,
                                            SettingsSurface {
                                                surface: surface_id,
                                            },
                                        )
                                        .absolute()
                                        .inset_0()
                                        .pointer_events(PointerEvents::BoxNone),
                                )
                                .into_element()
                        }
                        SettingsRoute::Unavailable => {
                            log::error!(
                                "Settings renderer unavailable on surface {surface}: missing renderSettings (standalone VPN overlay)"
                            );
                            settings_layer_alert(covered)
                        }
                        SettingsRoute::Native => {
                            #[cfg(any(test, not(patina_embedded_ui)))]
                            {
                                super::layer(store, kit, touch, covered).into_element()
                            }
                            #[cfg(all(patina_embedded_ui, not(test)))]
                            {
                                log::error!(
                                    "Settings renderer unavailable on surface {surface}: missing renderSettings (standalone VPN overlay)"
                                );
                                settings_layer_alert(covered)
                            }
                        }
                    })
                })
            },
        )
    })
    .into_element()
}
