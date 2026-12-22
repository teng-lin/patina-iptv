//! The TSX Settings host. A native control build can also boot a plain
//! Rust App with no MixedRoot. An embedded desktop has no such renderer.
use super::{device, model::Model};
use crate::kit::facts::{Kit, TouchHook};
use crate::stores::settings_screen::{EditorKind, SettingsStore};
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, JsObject)]
pub struct SettingsSurface {
    pub surface: u32,
}

pub(crate) fn mixed_layer(
    surface: usize,
    render: Option<Prop<Option<Renderer<SettingsSurface>>>>,
    bind: impl Fn(Model) + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    let render = render.filter(|r| r.get_untracked().is_some());
    #[cfg(not(patina_embedded_ui))]
    let Some(render) = render else {
        return super::layer(store, kit, touch, covered).into_element();
    };
    #[cfg(patina_embedded_ui)]
    let render = render.expect("embedded Settings requires a registered Settings renderer");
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
            view()
                .absolute()
                .inset_0()
                .test_id("settings-screen")
                .accessibility_elements_hidden(covered)
                .child(dynamic(move || {
                    let editor = kind.get();
                    untracked(move || match editor {
                        Some(EditorKind::VpnPhoneSetup) => {
                            device::vpn_phone_setup(store, kit, touch).into_element()
                        }
                        Some(EditorKind::VpnScanQr) => {
                            device::vpn_scan_qr(store, kit, touch).into_element()
                        }
                        _ => {
                            // A return from a native dialog gets a fresh mount, even
                            // if every visible row is identical to the old projection.
                            bind(model);
                            let key = format!("settings:{surface_id}");
                            render
                                .get_untracked()
                                .expect("Settings renderer registered")
                                .render(
                                    key,
                                    SettingsSurface {
                                        surface: surface_id,
                                    },
                                )
                                .absolute()
                                .inset_0()
                                .into_element()
                        }
                    })
                }))
        },
    )
    .otherwise(move || {
        when(
            move || !store.is_open() && store.vpn_overlay().1.is_some(),
            move || {
                bind(Model::mount(store).with_kit(kit).with_cover(covered));
                let key = format!("settings-vpn:{surface_id}");
                view()
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::BoxNone)
                    .test_id("settings-layer")
                    .accessibility_elements_hidden(covered)
                    .child(
                        render
                            .get_untracked()
                            .expect("Settings renderer registered")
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
            },
        )
    })
    .into_element()
}
