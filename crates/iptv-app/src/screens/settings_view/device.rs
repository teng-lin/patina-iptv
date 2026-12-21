//! Device UI shared by both Settings hosts. The QR payload, local pairing
//! address and camera stay in Rust for the entire lifetime of these dialogs.
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use super::{DIALOG_W, WHITE};
use crate::host::qr_scan::QrScanMode;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::qr_scanner::{self, QrCameraState};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::settings_screen::{EditorAction, SettingsStore, VpnAction, VpnEditorView};
use crate::theme::{ERROR, RADIUS};
use crate::tint;

pub(super) fn vpn_phone_setup(
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    let size = Scale::new();
    let state = computed(move || store.vpn_overlay().2);
    let qr_markup = computed(move || {
        state.with(|v| match v {
            Some(VpnEditorView::PhoneSetup { qr_svg, .. }) => qr_svg.clone(),
            _ => String::new(),
        })
    });
    let expired =
        move || state.with(|v| matches!(v, Some(VpnEditorView::PhoneSetup { expired: true, .. })));
    let focus = move || {
        state.with(|v| match v {
            Some(VpnEditorView::PhoneSetup { focus, .. }) => *focus,
            _ => 0,
        })
    };
    view()
        .test_id("vpn-phone-setup")
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(tint(0x000000, 0x70))
                .on_press(move || {
                    touch.notify();
                    store.editor_action(EditorAction::Vpn(VpnAction::Cancel));
                }),
        )
        .child(
            ui_kit::card_kit(kit, size, 720.0)
                .gap(move || size.px(14.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(ui_kit::title(size, move || tr("Set up from phone")))
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(20.0))
                        .items_center()
                        .child(
                            view()
                                .w(move || size.px(200.0))
                                .h(move || size.px(200.0))
                                .rounded(px(RADIUS))
                                .bg(rgb(WHITE))
                                .p(move || size.px(6.0))
                                .role(AccessibilityRole::Image)
                                .accessible(true)
                                .label(|| tr("VPN setup QR code"))
                                .child(dynamic(move || {
                                    let markup = qr_markup.get();
                                    if markup.is_empty() {
                                        view().into_element()
                                    } else {
                                        svg(ImageSrc::svg_markup(&markup))
                                            .w(percentage(1.0))
                                            .h(percentage(1.0))
                                            .into_element()
                                    }
                                })),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(move || size.px(8.0))
                                .child(ui_kit::body(size, move || {
                                    if expired() {
                                        tr("This setup code expired. Choose Show new code to try again.")
                                    } else {
                                        tr("Point your phone or tablet camera at this QR code (same trusted home Wi-Fi). Expires in 5 minutes.")
                                    }
                                }))
                                .child(ui_kit::caption(size, move || {
                                    state.with(|v| match v {
                                        Some(VpnEditorView::PhoneSetup { short_url, .. }) => {
                                            short_url.clone()
                                        }
                                        _ => String::new(),
                                    })
                                }))
                                .child(when(
                                    move || {
                                        state.with(|v| {
                                            matches!(
                                                v,
                                                Some(VpnEditorView::PhoneSetup {
                                                    error: Some(_),
                                                    ..
                                                })
                                            )
                                        })
                                    },
                                    move || {
                                        ui_kit::body(size, move || {
                                            state.with(|v| match v {
                                                Some(VpnEditorView::PhoneSetup {
                                                    error: Some(e),
                                                    ..
                                                }) => e.clone(),
                                                _ => String::new(),
                                            })
                                        })
                                        .text_color(rgb(ERROR))
                                    },
                                )),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(10.0))
                        .justify_end()
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || {
                                if expired() {
                                    tr("Show new code")
                                } else {
                                    tr("Extend 5 min")
                                }
                            },
                            move || focus() == 0 && kit.keys_shown(),
                            move || {
                                if expired() {
                                    store.editor_action(EditorAction::Vpn(
                                        VpnAction::RestartPhoneSetup,
                                    ));
                                } else {
                                    store.editor_action(EditorAction::Vpn(
                                        VpnAction::ExtendPhoneSetup,
                                    ));
                                }
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Enter link on TV"),
                            move || focus() == 1 && kit.keys_shown(),
                            move || {
                                store.editor_action(EditorAction::Vpn(VpnAction::FallbackEnterLink))
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Cancel"),
                            move || focus() == 2 && kit.keys_shown(),
                            move || store.editor_action(EditorAction::Vpn(VpnAction::Cancel)),
                        )),
                ),
        )
}

pub(super) fn vpn_scan_qr(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let state = computed(move || store.vpn_overlay().2);
    let camera = computed(move || {
        state.with(|v| match v {
            Some(VpnEditorView::ScanQr { camera, .. }) => *camera,
            _ => QrCameraState::Unavailable,
        })
    });
    let checking = computed(move || {
        state.with(|v| matches!(v, Some(VpnEditorView::ScanQr { checking: true, .. })))
    });
    let has_error = computed(move || {
        state.with(|v| matches!(v, Some(VpnEditorView::ScanQr { error: Some(_), .. })))
    });
    let show_viewfinder = computed(move || {
        !checking.get()
            && !has_error.get()
            && matches!(camera.get(), QrCameraState::Live | QrCameraState::Denied)
    });
    let focus = move || {
        state.with(|v| match v {
            Some(VpnEditorView::ScanQr { focus, .. }) => *focus,
            _ => 0,
        })
    };
    let has_primary =
        move || !checking.get() && (has_error.get() || camera.get() == QrCameraState::Denied);
    view()
        .test_id("vpn-scan-qr")
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(tint(0x000000, 0x70))
                .on_press(move || {
                    touch.notify();
                    store.editor_action(EditorAction::Vpn(VpnAction::Cancel));
                }),
        )
        .child(
            ui_kit::card_kit(kit, size, DIALOG_W)
                .gap(move || size.px(14.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(ui_kit::title(size, move || tr("Scan QR code")))
                .child(dynamic(move || {
                    if show_viewfinder.get() {
                        let max_side = move || {
                            let height = crate::kit::viewport::size().height.0;
                            let left = height - size.text_scaled(320.0);
                            px(left.clamp(200.0, 320.0))
                        };
                        view()
                            .items_center()
                            .gap(move || size.px(12.0))
                            .child(qr_scanner::viewfinder_frame(
                                QrScanMode::Text,
                                "vpn-qr-viewfinder",
                                max_side,
                                move || {
                                    state.with(|v| match v {
                                        Some(VpnEditorView::ScanQr { asks, .. }) => *asks,
                                        _ => 0,
                                    })
                                },
                                move |event| {
                                    store.editor_action(EditorAction::Vpn(
                                        VpnAction::ScannerEvent(event),
                                    ));
                                },
                            ))
                            .child(ui_kit::body(size, move || {
                                if camera.get() == QrCameraState::Denied {
                                    tr("Allow camera access for Patina in system settings.")
                                } else {
                                    tr("Point the camera at the code. It imports by itself.")
                                }
                            }))
                            .into_element()
                    } else if checking.get() {
                        ui_kit::body(size, move || tr("Checking link…"))
                            .test_id("vpn-scan-qr-checking")
                            .into_element()
                    } else if has_error.get() {
                        ui_kit::body(size, move || {
                            state.with(|v| match v {
                                Some(VpnEditorView::ScanQr { error: Some(e), .. }) => e.clone(),
                                _ => String::new(),
                            })
                        })
                        .test_id("vpn-scan-qr-error")
                        .text_color(rgb(ERROR))
                        .into_element()
                    } else {
                        ui_kit::body(size, move || tr("Camera is not available on this device."))
                            .into_element()
                    }
                }))
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(10.0))
                        .justify_end()
                        .child(when(has_primary, move || {
                            ui_kit::button_kit(
                                kit,
                                touch,
                                size,
                                move || {
                                    if has_error.get() {
                                        tr("Scan again")
                                    } else {
                                        tr("Allow camera")
                                    }
                                },
                                move || focus() == 0 && kit.keys_shown(),
                                move || {
                                    if has_error.get() {
                                        store.editor_action(EditorAction::Vpn(VpnAction::RescanQr));
                                    } else {
                                        store.editor_action(EditorAction::Vpn(
                                            VpnAction::AllowCamera,
                                        ));
                                    }
                                },
                            )
                        }))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Enter link"),
                            move || {
                                let idx = usize::from(has_primary());
                                focus() == idx && kit.keys_shown()
                            },
                            move || {
                                store.editor_action(EditorAction::Vpn(VpnAction::FallbackEnterLink))
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Cancel"),
                            move || {
                                let idx = usize::from(has_primary()) + 1;
                                focus() == idx && kit.keys_shown()
                            },
                            move || store.editor_action(EditorAction::Vpn(VpnAction::Cancel)),
                        )),
                ),
        )
}
