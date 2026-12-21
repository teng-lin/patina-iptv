//! The TSX Settings host. A native control build can also boot a plain
//! Rust App with no MixedRoot. An embedded desktop has no such renderer.
use super::{device, model::Model};
use crate::kit::facts::{Kit, TouchHook};
use crate::stores::settings_screen::{EditorKind, SettingsStore};
use nsh_core::prelude::*;

pub(crate) fn mixed_layer(
    slot: Option<Prop<Option<Slot>>>,
    bind: impl Fn(Model) + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    let slot = slot.filter(|s| s.get_untracked().is_some());
    #[cfg(not(patina_embedded_ui))]
    let Some(slot) = slot else {
        return super::layer(store, kit, touch, covered).into_element();
    };
    #[cfg(patina_embedded_ui)]
    let slot = slot.expect("embedded Settings requires a registered window surface");

    // Keep one model for the full opening, including trips to native device
    // dialogs. Visibility fences JS commands while a device dialog is up.
    when(
        move || store.is_open(),
        move || {
            let model = Model::mount(store).with_kit(kit);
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
                            slot.place(|s| s.absolute().inset_0()).into_element()
                        }
                    })
                }))
        },
    )
    .otherwise(move || {
        when(
            move || !store.is_open() && store.vpn_overlay().1.is_some(),
            move || {
                bind(Model::mount(store).with_kit(kit));
                view()
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::BoxNone)
                    .test_id("settings-layer")
                    .accessibility_elements_hidden(covered)
                    .child(slot.place(|s| {
                        s.absolute()
                            .inset_0()
                            .pointer_events(PointerEvents::BoxNone)
                    }))
            },
        )
    })
    .into_element()
}
