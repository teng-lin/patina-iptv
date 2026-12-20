//! Pure view for the settings screen's editors and dialogs (`SettingsStore`).

use std::rc::Rc;

use nsh_core::Checked;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use super::WHITE;
use crate::host::qr_scan::QrScanMode;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::TITLE;
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::qr_scanner::{self, QrCameraState};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::kit::ui_kit::entry::{self, KitSheet};
use crate::stores::settings_screen::{
    EditorAction, EditorKind, SettingsStore, VpnAction, VpnEditorView,
};
use crate::theme::{ERROR, LIST_TEXT, RADIUS, RESTING_ALPHA};
use crate::tint;

/// The side panels' widths and the dialogs' (dp at full size).
const CHOICE_W: f32 = 400.0;
const DIALOG_W: f32 = 480.0;

pub(super) fn layer(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let kind = computed(move || store.vpn_overlay().0);
    view()
        .test_id("settings-editor")
        .absolute()
        .inset_0()
        .child(dynamic(move || {
            let shown = kind.get();
            untracked(move || match shown {
                Some(EditorKind::Choice) => choice(store, kit, touch).into_element(),
                Some(EditorKind::Number) => stepper(store, kit, touch).into_element(),
                Some(EditorKind::Text) => text_sheet(store, kit, touch).into_element(),
                Some(EditorKind::Confirm) => confirm(store, kit, touch).into_element(),
                Some(EditorKind::VpnLink) => vpn_link(store, kit, touch).into_element(),
                Some(EditorKind::VpnPhoneSetup) => {
                    vpn_phone_setup(store, kit, touch).into_element()
                }
                Some(EditorKind::VpnScanQr) => vpn_scan_qr(store, kit, touch).into_element(),
                Some(EditorKind::VpnServerPicker) => {
                    vpn_server_picker(store, kit, touch).into_element()
                }
                None => view().into_element(),
            })
        }))
}

fn backdrop(store: SettingsStore, touch: TouchHook) -> View {
    view()
        .absolute()
        .inset_0()
        .bg(tint(0x000000, 0x60))
        .on_press(move || {
            touch.notify();
            store.editor_action(EditorAction::Cancel);
        })
}

fn button(
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    ui_kit::button_kit(kit, touch, size, move || tr(label), || false, on_press)
}

fn entry_mark(kit: Kit, focused: bool) -> Mark {
    Mark::of(focused && kit.keys_shown(), false)
}

fn side(kit: Kit, size: Scale, width: f32) -> View {
    view()
        .w(move || size.px(width))
        .pt_safe_area()
        .p(move || size.px(14.0))
        .gap(move || size.px(4.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
}

fn dialog(kit: Kit, size: Scale) -> View {
    ui_kit::card_kit(kit, size, DIALOG_W)
        .gap(move || size.px(14.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
}

fn choice(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let list = element_ref();
    let state = computed(move || store.choice_editor());
    let focus = computed(move || state.with(|c| c.as_ref().map(|c| c.focus)));
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let entry = move |at: Position| {
        let selected = move || state.with(|c| c.as_ref().is_some_and(|c| c.selected == at.index()));
        let swatch = move || {
            state.with(|c| {
                c.as_ref()
                    .and_then(|c| c.options.get(at.index()).and_then(|(_, s)| *s))
            })
        };
        let label = move || {
            state.with(|c| {
                let Some(c) = c.as_ref() else {
                    return String::new();
                };
                let Some((name, _)) = c.options.get(at.index()) else {
                    return String::new();
                };
                format!(
                    "{}{name}",
                    if c.selected == at.index() {
                        "✓  "
                    } else {
                        "    "
                    }
                )
            })
        };
        let mark = move || entry_mark(kit, focus.get() == Some(at.index()));
        list_rows::row(size, ROW, mark)
            .role(AccessibilityRole::Option)
            .accessibility_state(move || AccessibilityState {
                selected: selected(),
                checked: Some(if selected() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .flex_row()
            .items_center()
            .justify_start()
            .gap(move || size.px(10.0))
            .on_press(move || {
                touch.notify();
                store.editor_action(EditorAction::Pick(at.index()));
            })
            .child(
                list_rows::name(size, label)
                    .flex_1()
                    .text_color(move || mark().text()),
            )
            .child(
                view()
                    .w(move || size.px(18.0))
                    .h(move || size.px(18.0))
                    .rounded(px(4.0))
                    .border(px(1.0))
                    .border_color(move || mark().text())
                    .bg(move || swatch().map_or(tint(WHITE, 0), rgb))
                    .opacity(move || if swatch().is_some() { 1.0_f32 } else { 0.0 }),
            )
    };
    view()
        .absolute()
        .inset_0()
        .flex_row()
        .justify_end()
        .child(backdrop(store, touch))
        .child(
            side(kit, size, CHOICE_W)
                .child(
                    ui_kit::title(size, move || {
                        state.with(|c| c.as_ref().map_or("", |c| c.subject))
                    })
                    .px(move || size.px(14.0))
                    .py(move || size.px(8.0)),
                )
                .child(
                    nsh_core::element::list(
                        move || state.with(|c| c.as_ref().map_or(0, |c| c.options.len())),
                        entry,
                    )
                    .estimated_item_size(list_rows::pitch(size, ROW))
                    .element_ref(&list)
                    .flex_1(),
                ),
        )
}

fn step_button(
    touch: TouchHook,
    size: Scale,
    label: &'static str,
    act: impl Fn() + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Button)
        .label(label)
        .w(move || size.px(56.0))
        .h(move || size.px(ui_kit::TOUCH))
        .items_center()
        .justify_center()
        .rounded(px(RADIUS))
        .bg(tint(WHITE, RESTING_ALPHA * 2))
        .on_press(move || {
            touch.notify();
            act();
        })
        .child(
            text(label)
                .text_size(move || size.text_px(TITLE))
                .text_color(rgb(LIST_TEXT)),
        )
}

fn stepper(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let state = computed(move || store.number_editor());
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(backdrop(store, touch))
        .child(
            dialog(kit, size)
                .child(
                    ui_kit::title(size, move || {
                        state.with(|n| n.as_ref().map_or("", |n| n.subject))
                    })
                    .px(move || size.px(14.0))
                    .py(move || size.px(8.0)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(move || size.px(20.0))
                        .child(step_button(touch, size, "−", move || {
                            store.editor_action(EditorAction::Step(-1));
                        }))
                        .child(
                            ui_kit::title(size, move || {
                                state.with(|n| {
                                    format!("◀  {}  ▶", n.as_ref().map_or("", |n| n.shown.as_str()))
                                })
                            })
                            .text_color(move || rgb(kit.with_theme(|t| t.accent.light))),
                        )
                        .child(step_button(touch, size, "+", move || {
                            store.editor_action(EditorAction::Step(1));
                        })),
                )
                .child(
                    ui_kit::caption(size, move || {
                        state.with(|n| n.as_ref().map_or_else(String::new, |n| n.range.clone()))
                    })
                    .px(move || size.px(14.0)),
                )
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(12.0))
                        .justify_end()
                        .child(button(kit, touch, size, "Cancel", move || {
                            store.editor_action(EditorAction::Cancel);
                        }))
                        .child(button(kit, touch, size, "Keep", move || {
                            store.editor_action(EditorAction::Commit);
                        })),
                ),
        )
}

fn text_sheet(store: SettingsStore, kit: Kit, touch: TouchHook) -> View {
    let initial_label = store
        .text_editor()
        .map_or_else(String::new, |t| t.subject.to_owned());
    let current = move || store.text_editor().map_or_else(String::new, |t| t.text);
    let note = move || {
        if store.text_editor().is_some_and(|t| t.invalid) {
            tr("That is not a valid value here").to_owned()
        } else {
            String::new()
        }
    };
    entry::panel_kit(
        kit,
        touch,
        KitSheet {
            label: initial_label,
            placeholder: "",
            keyboard: KeyboardType::Default,
            masked: false,
            current: Rc::new(current),
            note: Rc::new(note),
            set: Rc::new(move |t: &str| {
                store.editor_action(EditorAction::SetText(t.to_owned()));
            }),
            done: Rc::new(move || store.editor_action(EditorAction::Commit)),
            cancel: Rc::new(move || store.editor_action(EditorAction::Cancel)),
        },
    )
}

fn confirm(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let state = computed(move || store.confirm_editor());
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .child(backdrop(store, touch))
        .child(
            dialog(kit, size)
                .child(ui_kit::title(size, move || {
                    state.with(|c| format!("{}?", c.as_ref().map_or("", |c| c.subject)))
                }))
                .child(ui_kit::body(size, move || {
                    state.with(|c| c.as_ref().map_or("", |c| c.question))
                }))
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(12.0))
                        .justify_end()
                        .child(button(kit, touch, size, "Cancel", move || {
                            store.editor_action(EditorAction::Cancel);
                        }))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || state.with(|c| c.as_ref().map_or("", |c| c.subject)),
                            || true,
                            move || store.editor_action(EditorAction::Commit),
                        )),
                ),
        )
}

fn vpn_link(store: SettingsStore, kit: Kit, touch: TouchHook) -> View {
    let initial = store.vpn_overlay().2;
    let (label, placeholder) = match initial {
        Some(VpnEditorView::Link {
            title, placeholder, ..
        }) => (title, placeholder),
        _ => (String::new(), ""),
    };
    let current = move || match store.vpn_overlay().2 {
        Some(VpnEditorView::Link { text, .. }) => text,
        _ => String::new(),
    };
    let note = move || match store.vpn_overlay().2 {
        Some(VpnEditorView::Link { note, .. }) => note,
        _ => String::new(),
    };
    entry::panel_kit(
        kit,
        touch,
        KitSheet {
            label,
            placeholder,
            keyboard: KeyboardType::Url,
            masked: false,
            current: Rc::new(current),
            note: Rc::new(note),
            set: Rc::new(move |t: &str| {
                store.editor_action(EditorAction::Vpn(VpnAction::SetLinkText(t.to_owned())));
            }),
            done: Rc::new(move || store.editor_action(EditorAction::Vpn(VpnAction::SubmitLink))),
            cancel: Rc::new(move || store.editor_action(EditorAction::Vpn(VpnAction::Cancel))),
        },
    )
}

fn vpn_phone_setup(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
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

fn vpn_scan_qr(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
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

fn vpn_server_picker(store: SettingsStore, kit: Kit, touch: TouchHook) -> impl IntoElement {
    let size = Scale::new();
    let list = element_ref();
    let state = computed(move || store.vpn_overlay().2);
    let focus = computed(move || {
        state.with(|v| match v {
            Some(VpnEditorView::ServerPicker {
                focus,
                footer_focus: None,
                ..
            }) => Some(*focus),
            _ => None,
        })
    });
    let footer_focus = move || {
        state.with(|v| match v {
            Some(VpnEditorView::ServerPicker { footer_focus, .. }) => *footer_focus,
            _ => None,
        })
    };
    let is_import = move || {
        state.with(|v| {
            matches!(
                v,
                Some(VpnEditorView::ServerPicker {
                    is_import: true,
                    ..
                })
            )
        })
    };
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let entry = move |at: Position| {
        let selected = move || {
            state.with(|v| {
                matches!(
                    v,
                    Some(VpnEditorView::ServerPicker { selected, .. }) if *selected == at.index()
                )
            })
        };
        let label = move || {
            state.with(|v| {
                let Some(VpnEditorView::ServerPicker {
                    options, selected, ..
                }) = v
                else {
                    return String::new();
                };
                let Some((name, proto)) = options.get(at.index()) else {
                    return String::new();
                };
                let prefix = if *selected == at.index() {
                    "✓  "
                } else {
                    "    "
                };
                if proto.is_empty() {
                    format!("{prefix}{name}")
                } else {
                    format!("{prefix}{name}  ·  {proto}")
                }
            })
        };
        let spoken = move || {
            state.with(|v| {
                let Some(VpnEditorView::ServerPicker { options, .. }) = v else {
                    return String::new();
                };
                let Some((name, proto)) = options.get(at.index()) else {
                    return String::new();
                };
                if proto.is_empty() {
                    name.clone()
                } else {
                    format!("{name}, {proto}")
                }
            })
        };
        let mark = move || entry_mark(kit, focus.get() == Some(at.index()));
        list_rows::row(size, ROW, mark)
            .role(AccessibilityRole::Option)
            .accessible(true)
            .label(spoken)
            .accessibility_state(move || AccessibilityState {
                selected: selected(),
                checked: Some(if selected() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .on_press(move || {
                touch.notify();
                store.editor_action(EditorAction::Vpn(VpnAction::PickServer(at.index())));
            })
            .child(
                list_rows::name(size, label).text_color(move || match mark() {
                    Mark::Focused => Mark::Focused.text(),
                    _ if selected() => rgb(kit.with_theme(|t| t.accent.light)),
                    _ => rgb(LIST_TEXT),
                }),
            )
    };
    view()
        .test_id("vpn-server-picker")
        .absolute()
        .inset_0()
        .flex_row()
        .child(view().flex_1().bg(tint(0x000000, 0x60)).on_press(move || {
            touch.notify();
            store.editor_action(EditorAction::Vpn(VpnAction::Cancel));
        }))
        .child(
            side(kit, size, 520.0)
                .child(
                    ui_kit::title(size, move || {
                        state.with(|v| match v {
                            Some(VpnEditorView::ServerPicker { title, .. }) => title.clone(),
                            _ => String::new(),
                        })
                    })
                    .px(move || size.px(14.0))
                    .py(move || size.px(6.0)),
                )
                .child(
                    ui_kit::caption(size, move || {
                        state.with(|v| match v {
                            Some(VpnEditorView::ServerPicker { subtitle, .. }) => subtitle.clone(),
                            _ => String::new(),
                        })
                    })
                    .px(move || size.px(14.0)),
                )
                .child(
                    nsh_core::element::list(
                        move || {
                            state.with(|v| match v {
                                Some(VpnEditorView::ServerPicker { options, .. }) => options.len(),
                                _ => 0,
                            })
                        },
                        entry,
                    )
                    .estimated_item_size(list_rows::pitch(size, ROW))
                    .element_ref(&list)
                    .flex_1(),
                )
                .child(when(is_import, move || {
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(move || size.px(10.0))
                        .justify_end()
                        .pt(move || size.px(8.0))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Cancel"),
                            move || footer_focus() == Some(0) && kit.keys_shown(),
                            move || store.editor_action(EditorAction::Vpn(VpnAction::Cancel)),
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Save"),
                            move || footer_focus() == Some(1) && kit.keys_shown(),
                            move || {
                                store.editor_action(EditorAction::Vpn(VpnAction::SaveImport {
                                    turn_on: false,
                                }))
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Save and turn on"),
                            move || footer_focus() == Some(2) && kit.keys_shown(),
                            move || {
                                store.editor_action(EditorAction::Vpn(VpnAction::SaveImport {
                                    turn_on: true,
                                }))
                            },
                        ))
                })),
        )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::vpn::VpnState;
    use iptv_presentation::settings::screen::{Offer, RowId};
    use iptv_settings::Settings;
    use nsh_core::{EventKind, EventPayload};
    use zeroize::Zeroizing;

    use super::*;
    use crate::host::vpn::{CachedNode, ImportResult, PendingImport, VpnCommand, VpnReply};
    use crate::host::vpn_handoff::{HandoffSession, IncomingSubmission};
    use crate::kit::facts::{InputFacts, ThemeFacts};
    use crate::stores::fakes::settings::{self as fake_settings, FakeSettingsPort};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use crate::stores::settings_screen::SettingsPort;
    use crate::test_support::headless::Headless;

    /// Polls each task once when spawned and keeps the unfinished ones for
    /// [`Tasks::run`], so a test decides when a waiting task looks again.
    #[derive(Clone, Default)]
    struct Tasks(Rc<RefCell<Vec<BoxFuture<()>>>>);
    impl Tasks {
        fn poll(mut task: BoxFuture<()>) -> Option<BoxFuture<()>> {
            match task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(()) => None,
                Poll::Pending => Some(task),
            }
        }
        fn run(&self) {
            let waiting = std::mem::take(&mut *self.0.borrow_mut());
            let still: Vec<_> = waiting.into_iter().filter_map(Self::poll).collect();
            self.0.borrow_mut().extend(still);
        }
    }
    impl TaskPort for Tasks {
        fn spawn(&self, task: BoxFuture<()>) {
            if let Some(task) = Self::poll(task) {
                self.0.borrow_mut().push(task);
            }
        }
    }

    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    /// A settings store on the fake port, with the VPN commands it sent.
    #[derive(Clone)]
    struct Rig {
        store: SettingsStore,
        port: FakeSettingsPort,
        tasks: Tasks,
        sent: Signal<Vec<String>>,
    }

    type Buttons = Vec<(&'static str, Box<dyn Fn()>)>;

    impl Rig {
        fn new(vpn: VpnState) -> Self {
            let port = FakeSettingsPort::new(signal(Arc::new(Settings::default())));
            port.vpn.set(vpn);
            let tasks = Tasks::default();
            let store =
                SettingsStore::new(port, tasks.clone(), Quiet, Quiet, fake_settings::hooks());
            store.open();
            Self {
                store,
                port,
                tasks,
                sent: signal(Vec::new()),
            }
        }

        /// Answers VPN commands with `answer`, logging each one it answers.
        fn script(&self, answer: impl Fn(&VpnCommand) -> Option<(String, VpnReply)> + 'static) {
            let sent = self.sent;
            let answer = Rc::new(RefCell::new(answer));
            self.port.vpn_script.with(move |script| {
                *script = Some(Rc::new(move |command: &VpnCommand| {
                    let (said, reply) = (answer.borrow())(command)?;
                    sent.update(|log| log.push(said));
                    Some(Box::pin(async move { reply }) as BoxFuture<VpnReply>)
                }));
            });
        }

        fn tap(&self, page: &str, key: &'static str) {
            self.tap_offered(page, key, Offer::Active);
        }

        /// Taps `key` on `page`, offering it as `offer` if the fake does not.
        fn tap_offered(&self, page: &str, key: &'static str, offer: Offer) {
            if self.port.platform_offer(key) == Offer::Hidden {
                self.port.offered.with(|offered| offered.push((key, offer)));
                self.store.refresh_screen();
            }
            let at = self
                .store
                .pages_view()
                .0
                .iter()
                .position(|p| p.key == page)
                .unwrap();
            self.store.tap_page(at);
            self.store.tap_row(RowId::Key(key));
        }
    }

    /// The editors layer over a store `setup` opens an editor on, under the
    /// buttons `setup` returns, and the VPN commands the store sent.
    fn fixture(vpn: VpnState, setup: fn(&Rig) -> Buttons) -> impl IntoElement {
        let rig = Rig::new(vpn);
        let buttons = setup(&rig);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        let sent = rig.sent;
        let cleared = rig.port.watch_order_refreshes;
        let mut root = view()
            .w(percentage(1.0))
            .h(percentage(1.0))
            .child(text(move || format!("Sent: {}", sent.get().join(", "))))
            .child(text(move || format!("History cleared: {}", cleared.get())));
        for (label, act) in buttons {
            let tasks = rig.tasks.clone();
            root = root.child(text(label).on_press(move || {
                act();
                tasks.run();
            }));
        }
        root.child(layer(rig.store, kit, TouchHook::new(|| {})))
    }

    fn start<C: nsh_core::element::Component + 'static>() -> Headless
    where
        C::Props: Default,
    {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<C>());
        Headless::start_controlled(config).unwrap()
    }

    /// Presses the fixture's own button (under the full-screen layer, so by its node).
    fn press_button(app: &mut Headless, label: &str) {
        let button = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.text.as_ref().is_some_and(|t| t.text.text == label))
            .unwrap()
            .id;
        app.engine()
            .control()
            .dispatch_event(button, EventKind::Press, EventPayload::None);
        app.settle();
    }

    /// Presses beside the panel of the overlay `test_id` names: the topmost
    /// view there, inside that overlay, is its backdrop.
    fn press_beside(app: &mut Headless, test_id: &str) {
        let nodes = app.screen().layout_nodes();
        let overlay = nodes
            .iter()
            .find(|n| n.test_id.as_deref() == Some(test_id))
            .unwrap()
            .id;
        let inside = |mut id| loop {
            if id == overlay {
                return true;
            }
            match nodes.iter().find(|n| n.id == id) {
                Some(n) if n.parent != id => id = n.parent,
                _ => return false,
            }
        };
        let spot = point(px(8.0), px(8.0));
        let backdrop = nodes
            .iter()
            .rfind(|n| n.id != overlay && inside(n.id) && n.bounds.contains(&spot))
            .unwrap()
            .id;
        app.engine()
            .control()
            .dispatch_event(backdrop, EventKind::Press, EventPayload::None);
        app.settle();
    }

    /// The text field of the open sheet, as a selector.
    fn field(app: &mut Headless) -> String {
        app.wait_until("a text field", nsh_testing::WAIT, |screen| {
            screen
                .layout_nodes()
                .iter()
                .any(|n| matches!(n.kind, nsh_core::ViewKind::Input) && !n.hidden)
        })
        .unwrap();
        let id = app
            .screen()
            .layout_nodes()
            .into_iter()
            .filter(|n| matches!(n.kind, nsh_core::ViewKind::Input) && !n.hidden)
            .map(|n| n.id)
            .next_back()
            .unwrap();
        format!("view:{id}")
    }

    /// A button by its spoken name (a button's text is part of its name).
    fn button(name: &str) -> String {
        format!("role:button[{name}]")
    }

    /// Whether a text on screen reads exactly `text`, leading spaces and all.
    fn reads(app: &Headless, text: &str) -> bool {
        app.screen().texts().contains(&text)
    }

    fn sent(app: &Headless) -> String {
        app.screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("Sent: "))
            .unwrap()
            .to_owned()
    }

    #[component]
    fn TextFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            rig.tap_offered("advanced", "general.udp_proxy", Offer::Advanced);
            Vec::new()
        })
    }

    /// A value the setting refuses keeps the sheet open with a note saying
    /// so; Cancel then closes it.
    #[test]
    fn a_refused_value_keeps_the_text_sheet_open_with_a_note() {
        let mut app = start::<TextFixture>();
        let input = field(&mut app);
        let note = "That is not a valid value here";
        assert!(!app.screen().shows(note));
        app.type_text(&input, "not a relay").unwrap();
        app.press(&button("Done")).unwrap();
        // The note is part of the sheet, so seeing it shows the sheet stayed open.
        app.wait_for(&format!("text:{note}")).unwrap();
        app.press(&button("Cancel")).unwrap();
        app.wait_until("the sheet closed", nsh_testing::WAIT, |screen| {
            !screen
                .layout_nodes()
                .iter()
                .any(|n| matches!(n.kind, nsh_core::ViewKind::Input) && !n.hidden)
        })
        .unwrap();
    }

    #[component]
    fn ChoiceFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            rig.tap("general", "general.clock");
            Vec::new()
        })
    }

    /// A press beside a choice panel cancels it.
    #[test]
    fn a_press_beside_a_choice_panel_cancels_it() {
        let mut app = start::<ChoiceFixture>();
        app.wait_for("role:option").unwrap();
        press_beside(&mut app, "settings-editor");
        app.wait_for_gone("role:option", nsh_testing::WAIT).unwrap();
    }

    fn feed(names: &[(&str, &'static str)], skipped: usize) -> PendingImport {
        PendingImport::Feed {
            url: None,
            nodes: names
                .iter()
                .map(|(label, protocol)| CachedNode {
                    label: (*label).to_owned(),
                    protocol,
                    body: Zeroizing::new(String::new()),
                })
                .collect(),
            skipped,
            dns: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 53)),
        }
    }

    #[component]
    fn LinkFixture() -> impl IntoElement {
        fixture(VpnState::MissingProfile, |rig| {
            rig.script(|command| match command {
                VpnCommand::ImportText(text) if text == "bad" => Some((
                    "ImportText(bad)".into(),
                    VpnReply::Import(ImportResult::Failed("Generated link failure".into())),
                )),
                VpnCommand::ImportText(_) => Some((
                    "ImportText".into(),
                    VpnReply::Import(ImportResult::Ready(feed(
                        &[("Generated A", "vless"), ("Generated B", "ss")],
                        1,
                    ))),
                )),
                VpnCommand::SavePending {
                    selected, turn_on, ..
                } => Some((
                    format!("SavePending({selected}, {turn_on})"),
                    VpnReply::Ok(true),
                )),
                _ => None,
            });
            rig.tap("vpn", "vpn.enter_link");
            Vec::new()
        })
    }

    /// A refused VPN link is explained under the field; an accepted one
    /// lists its servers by name and protocol, ready to pick one and save it
    /// turned on.
    #[test]
    fn a_vpn_link_is_checked_then_its_servers_are_picked_and_saved() {
        let mut app = start::<LinkFixture>();
        app.wait_for("text:Enter VPN link").unwrap();
        let input = field(&mut app);
        app.type_text(&input, "bad").unwrap();
        app.press(&button("Done")).unwrap();
        app.wait_for("text:Generated link failure").unwrap();

        let input = field(&mut app);
        app.clear(&input).unwrap();
        app.type_text(&input, "vless://generated").unwrap();
        app.press(&button("Done")).unwrap();
        app.wait_for("id:vpn-server-picker").unwrap();
        let screen = app.screen();
        assert!(
            screen.shows("2 servers ready (1 unsupported skipped)"),
            "{:?}",
            screen.texts()
        );
        assert!(
            reads(&app, "✓  Generated A  ·  vless"),
            "{:?}",
            screen.texts()
        );
        assert!(
            reads(&app, "    Generated B  ·  ss"),
            "{:?}",
            screen.texts()
        );
        let second = "role:option[/^Generated B, ss$/]";
        assert_eq!(
            screen.accessibility_state(second).unwrap().checked,
            Some(Checked::False)
        );
        app.press(second).unwrap();
        app.settle();
        assert!(reads(&app, "✓  Generated B  ·  ss"));
        assert!(reads(&app, "    Generated A  ·  vless"));
        assert_eq!(
            app.screen().accessibility_state(second).unwrap().checked,
            Some(Checked::True)
        );
        app.press(&button("Save and turn on")).unwrap();
        app.wait_for_gone("id:vpn-server-picker", nsh_testing::WAIT)
            .unwrap();
        assert!(
            sent(&app).ends_with("SavePending(1, true)"),
            "{}",
            sent(&app)
        );
    }

    #[component]
    fn SaveOffFixture() -> impl IntoElement {
        fixture(VpnState::MissingProfile, |rig| {
            rig.script(|command| match command {
                VpnCommand::ImportText(_) => Some((
                    "ImportText".into(),
                    VpnReply::Import(ImportResult::Ready(feed(&[("Generated A", "vless")], 0))),
                )),
                VpnCommand::SavePending {
                    selected, turn_on, ..
                } => Some((
                    format!("SavePending({selected}, {turn_on})"),
                    VpnReply::Ok(true),
                )),
                _ => None,
            });
            rig.tap("vpn", "vpn.enter_link");
            rig.store
                .editor_action(EditorAction::Vpn(VpnAction::SetLinkText("ss://x".into())));
            rig.store
                .editor_action(EditorAction::Vpn(VpnAction::SubmitLink));
            Vec::new()
        })
    }

    /// One server is offered to save as a profile; Save keeps it off, and
    /// Cancel is offered beside it.
    #[test]
    fn a_single_server_is_saved_without_turning_it_on() {
        let mut app = start::<SaveOffFixture>();
        app.wait_for("id:vpn-server-picker").unwrap();
        let screen = app.screen();
        assert!(screen.shows("Save VPN profile"), "{:?}", screen.texts());
        assert!(screen.shows("Ready to save on this device."));
        assert!(screen.matches(&button("Cancel")).unwrap());
        app.press(&button("Save")).unwrap();
        app.wait_for_gone("id:vpn-server-picker", nsh_testing::WAIT)
            .unwrap();
        assert!(
            sent(&app).ends_with("SavePending(0, false)"),
            "{}",
            sent(&app)
        );
    }

    #[component]
    fn DnsFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            rig.tap("vpn", "vpn.dns");
            Vec::new()
        })
    }

    /// The DNS list names each server without a protocol, marks the custom
    /// address in use, saves nothing on its own, and on a TV-sized screen a
    /// press beside it cancels it.
    #[test]
    fn the_dns_list_reads_by_name_and_a_press_beside_it_cancels() {
        let mut app = start::<DnsFixture>();
        app.wait_for("id:vpn-server-picker").unwrap();
        let screen = app.screen();
        assert!(screen.shows("DNS server"), "{:?}", screen.texts());
        assert!(screen.shows("Used inside the VPN tunnel."));
        assert!(reads(&app, "✓  Custom IP…"), "{:?}", screen.texts());
        assert!(reads(&app, "    1.1.1.1"));
        assert!(screen.matches("role:option[Custom IP…]").unwrap());
        assert!(
            !screen.matches(&button("Save")).unwrap(),
            "no import footer"
        );
        // Beside the panel there is room only on a screen wider than it.
        app.set_viewport(nsh_core::geometry::Size::new(px(1280.0), px(720.0)))
            .unwrap();
        app.settle();
        press_beside(&mut app, "vpn-server-picker");
        app.wait_for_gone("id:vpn-server-picker", nsh_testing::WAIT)
            .unwrap();
    }

    /// A session's phone, and its clock until the code expires.
    type Phone = (
        futures_channel::mpsc::UnboundedSender<IncomingSubmission>,
        Option<futures_channel::oneshot::Sender<()>>,
    );

    #[component]
    fn PhoneFixture() -> impl IntoElement {
        fixture(VpnState::MissingProfile, |rig| {
            let sessions = RefCell::new(VecDeque::new());
            let phones: Rc<RefCell<VecDeque<Phone>>> = Rc::default();
            for _ in 0..2 {
                let (submit, incoming) = futures_channel::mpsc::unbounded();
                let (expire, expired) = futures_channel::oneshot::channel();
                let mut session = HandoffSession::for_test(incoming, expired);
                session.qr_svg = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'><rect width='1' height='1'/></svg>".into();
                sessions.borrow_mut().push_back(session);
                phones.borrow_mut().push_back((submit, Some(expire)));
            }
            rig.script(move |command| match command {
                VpnCommand::StartPhoneHandoff => Some((
                    "StartPhoneHandoff".into(),
                    VpnReply::Handoff(sessions.borrow_mut().pop_front()),
                )),
                VpnCommand::ImportRaw(_) => Some((
                    "ImportRaw".into(),
                    VpnReply::Import(ImportResult::Failed("Generated phone failure".into())),
                )),
                _ => None,
            });
            rig.tap("vpn", "vpn.setup_phone");
            let clock = Rc::clone(&phones);
            vec![
                (
                    "Phone sends",
                    Box::new(move || {
                        let (submission, _reply) = IncomingSubmission::for_test(b"generated");
                        phones.borrow()[0].0.unbounded_send(submission).unwrap();
                    }) as Box<dyn Fn()>,
                ),
                (
                    "Code expires",
                    Box::new(move || {
                        let expire = clock.borrow_mut()[0].1.take().unwrap();
                        expire.send(()).unwrap();
                    }),
                ),
            ]
        })
    }

    /// The phone setup shows its code and address, says why a phone's
    /// submission failed, offers a new code once it expires, and falls back
    /// to typing the link on this device.
    #[test]
    fn phone_setup_explains_failures_renews_an_expired_code_and_falls_back_to_a_link() {
        let mut app = start::<PhoneFixture>();
        app.wait_for("id:vpn-phone-setup").unwrap();
        let screen = app.screen();
        assert!(
            screen.shows("http://192.0.2.1:8080/s/test"),
            "{:?}",
            screen.texts()
        );
        assert!(screen.matches(&button("Extend 5 min")).unwrap());
        assert!(
            screen
                .layout_nodes()
                .iter()
                .any(|n| matches!(n.kind, nsh_core::ViewKind::Canvas)),
            "the QR code is drawn: {:?}",
            screen
                .layout_nodes()
                .iter()
                .map(|n| format!("{:?}", n.kind))
                .collect::<Vec<_>>()
        );
        assert!(!screen.shows("Generated phone failure"));

        press_button(&mut app, "Phone sends");
        app.wait_for("text:Generated phone failure").unwrap();

        press_button(&mut app, "Code expires");
        app.wait_for(&button("Show new code")).unwrap();
        assert!(
            app.screen()
                .shows("This setup code expired. Choose Show new code to try again."),
            "{:?}",
            app.screen().texts()
        );
        assert!(!app.screen().matches(&button("Extend 5 min")).unwrap());
        app.press(&button("Show new code")).unwrap();
        app.wait_for(&button("Extend 5 min")).unwrap();
        assert!(
            sent(&app).ends_with("StartPhoneHandoff, ImportRaw, StartPhoneHandoff"),
            "{}",
            sent(&app)
        );

        app.press(&button("Enter link on TV")).unwrap();
        app.wait_for_gone("id:vpn-phone-setup", nsh_testing::WAIT)
            .unwrap();
        app.wait_for("text:Enter VPN link").unwrap();
    }

    #[component]
    fn PhoneCancelFixture() -> impl IntoElement {
        fixture(VpnState::MissingProfile, |rig| {
            let mut senders = Vec::new();
            let mut sessions = VecDeque::new();
            for _ in 0..2 {
                let (submit, incoming) = futures_channel::mpsc::unbounded();
                let (expire, expired) = futures_channel::oneshot::channel();
                senders.push((submit, expire));
                sessions.push_back(HandoffSession::for_test(incoming, expired));
            }
            let sessions = RefCell::new(sessions);
            rig.script(move |command| {
                // The phone and the clock stay connected while the script lives.
                let _ = &senders;
                match command {
                    VpnCommand::StartPhoneHandoff => Some((
                        "StartPhoneHandoff".into(),
                        VpnReply::Handoff(sessions.borrow_mut().pop_front()),
                    )),
                    _ => None,
                }
            });
            rig.tap("vpn", "vpn.setup_phone");
            let again = rig.clone();
            vec![(
                "Open again",
                Box::new(move || again.tap("vpn", "vpn.setup_phone")) as Box<dyn Fn()>,
            )]
        })
    }

    /// Cancel, or a press beside the phone setup, closes it.
    #[test]
    fn phone_setup_closes_on_cancel_or_a_press_beside_it() {
        let mut app = start::<PhoneCancelFixture>();
        app.wait_for("id:vpn-phone-setup").unwrap();
        app.press(&format!("id:vpn-phone-setup >> {}", button("Cancel")))
            .unwrap();
        app.wait_for_gone("id:vpn-phone-setup", nsh_testing::WAIT)
            .unwrap();
        press_button(&mut app, "Open again");
        app.wait_for("id:vpn-phone-setup").unwrap();
        press_beside(&mut app, "vpn-phone-setup");
        app.wait_for_gone("id:vpn-phone-setup", nsh_testing::WAIT)
            .unwrap();
    }

    /// A fixture whose editor `key` on `page` opens at once and again on
    /// "Reopen".
    fn reopening(rig: &Rig, page: &'static str, key: &'static str) -> Buttons {
        rig.tap(page, key);
        let again = rig.clone();
        vec![(
            "Reopen",
            Box::new(move || again.tap(page, key)) as Box<dyn Fn()>,
        )]
    }

    #[component]
    fn ClockFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            reopening(rig, "general", "general.clock")
        })
    }

    /// Picking a choice keeps it and closes the panel; the panel then opens
    /// with that choice marked.
    #[test]
    fn a_picked_choice_is_kept_and_marked_next_time() {
        let mut app = start::<ClockFixture>();
        app.wait_for("role:option").unwrap();
        let picked = "role:option[/24-hour/]";
        assert_eq!(
            app.screen().accessibility_state(picked).unwrap().checked,
            Some(Checked::False)
        );
        app.press(picked).unwrap();
        app.wait_for_gone("role:option", nsh_testing::WAIT).unwrap();
        press_button(&mut app, "Reopen");
        app.wait_for("role:option").unwrap();
        assert!(reads(&app, "✓  24-hour"), "{:?}", app.screen().texts());
        assert_eq!(
            app.screen().accessibility_state(picked).unwrap().checked,
            Some(Checked::True)
        );
    }

    #[component]
    fn FontFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            rig.port.offered.with(|offered| {
                offered.push(("catchup.forward_step", Offer::Advanced));
            });
            rig.store.refresh_screen();
            reopening(rig, "advanced", "catchup.forward_step")
        })
    }

    fn shown_value(app: &Headless) -> String {
        app.screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("◀  "))
            .unwrap()
            .to_owned()
    }

    /// The stepper tells its range; + and − change the value shown; Keep
    /// keeps it, while Cancel drops a change.
    #[test]
    fn the_stepper_keeps_a_stepped_value_and_cancel_drops_one() {
        let mut app = start::<FontFixture>();
        app.wait_for(&button("Keep")).unwrap();
        let first = shown_value(&app);
        let texts = app.screen().texts();
        assert!(
            texts.iter().any(|t| t.starts_with("From ")
                && t.contains(" to ")
                && t.contains(", in steps of ")),
            "the range is told: {texts:?}"
        );
        app.press(&button("+")).unwrap();
        app.settle();
        let stepped = shown_value(&app);
        assert_ne!(stepped, first, "+ steps the value");
        app.press(&button("−")).unwrap();
        app.settle();
        assert_eq!(shown_value(&app), first, "− steps it back");
        app.press(&button("+")).unwrap();
        app.press(&button("Keep")).unwrap();
        app.wait_for_gone(&button("Keep"), nsh_testing::WAIT)
            .unwrap();

        press_button(&mut app, "Reopen");
        app.wait_for(&button("Keep")).unwrap();
        assert_eq!(shown_value(&app), stepped, "Keep kept it");
        app.press(&button("+")).unwrap();
        app.press(&button("Cancel")).unwrap();
        app.wait_for_gone(&button("Keep"), nsh_testing::WAIT)
            .unwrap();
        press_button(&mut app, "Reopen");
        app.wait_for(&button("Keep")).unwrap();
        assert_eq!(shown_value(&app), stepped, "Cancel dropped the step");
    }

    #[component]
    fn ConfirmFixture() -> impl IntoElement {
        fixture(VpnState::Off, |rig| {
            reopening(rig, "general", "history.clear")
        })
    }

    /// A confirmation asks its question; Cancel or a press beside it leaves
    /// without acting, and its own button confirms.
    #[test]
    fn a_confirmation_asks_and_only_its_own_button_confirms() {
        let mut app = start::<ConfirmFixture>();
        app.wait_until("a question", nsh_testing::WAIT, |screen| {
            screen.texts().iter().any(|t| t.ends_with('?'))
        })
        .unwrap();
        let title = app
            .screen()
            .texts()
            .into_iter()
            .find(|t| t.ends_with('?'))
            .unwrap()
            .to_owned();
        let subject = title.trim_end_matches('?').to_owned();
        assert!(app.screen().shows("History cleared: 0"));
        app.press(&button("Cancel")).unwrap();
        app.wait_for_gone(&format!("text:{title}"), nsh_testing::WAIT)
            .unwrap();

        press_button(&mut app, "Reopen");
        app.wait_for(&format!("text:{title}")).unwrap();
        press_beside(&mut app, "settings-editor");
        app.wait_for_gone(&format!("text:{title}"), nsh_testing::WAIT)
            .unwrap();
        assert!(
            app.screen().shows("History cleared: 0"),
            "nothing cleared yet"
        );

        press_button(&mut app, "Reopen");
        app.wait_for(&format!("text:{title}")).unwrap();
        app.press(&button(&subject)).unwrap();
        app.wait_for("text:History cleared: 1").unwrap();
        assert!(!app.screen().shows(&title));
    }

    #[component]
    fn VpnScanQrFixture() -> impl IntoElement {
        fixture(VpnState::MissingProfile, |rig| {
            rig.script(move |command| match command {
                VpnCommand::ImportText(text) if text == "not-vpn" => Some((
                    "ImportText(bad)".into(),
                    VpnReply::Import(ImportResult::Failed("Not a valid VPN link.".into())),
                )),
                VpnCommand::ImportText(text) if text == "vless://synthetic@example.invalid:443" => {
                    Some((
                        "ImportText(ok)".into(),
                        VpnReply::Import(ImportResult::Ready(PendingImport::Direct {
                            raw: zeroize::Zeroizing::new(text.as_bytes().to_vec()),
                            protocol: "VLESS",
                        })),
                    ))
                }
                _ => None,
            });
            reopening(rig, "vpn", "vpn.scan_qr")
        })
    }

    /// Live QR scanning for VPN opens the viewfinder, handles denied permission
    /// and invalid QR retry, and imports a recognized VPN QR code automatically.
    #[test]
    fn vpn_scan_qr_recognizes_code_automatically_and_handles_denied_error_and_cancel() {
        let mut app = start::<VpnScanQrFixture>();
        app.wait_for("id:vpn-scan-qr").unwrap();
        app.wait_for("id:vpn-qr-viewfinder").unwrap();

        // Denied permission shows Allow camera while keeping the viewfinder mounted.
        let viewfinder_id = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("vpn-qr-viewfinder"))
            .expect("viewfinder node")
            .id;
        app.engine().control().dispatch_event(
            viewfinder_id,
            nsh_core::EventKind::NativeEvent,
            nsh_core::EventPayload::Native {
                name: "camera".into(),
                data: serde_json::json!({ "state": "denied" }),
            },
        );
        app.wait_for(&button("Allow camera")).unwrap();
        app.press(&button("Allow camera")).unwrap();

        // Back to live, then scanning an invalid QR shows the error + Scan again.
        app.engine().control().dispatch_event(
            viewfinder_id,
            nsh_core::EventKind::NativeEvent,
            nsh_core::EventPayload::Native {
                name: "camera".into(),
                data: serde_json::json!({ "state": "live" }),
            },
        );
        app.wait_for_gone(&button("Allow camera"), nsh_testing::WAIT)
            .unwrap();
        app.engine().control().dispatch_event(
            viewfinder_id,
            nsh_core::EventKind::NativeEvent,
            nsh_core::EventPayload::Native {
                name: "code".into(),
                data: serde_json::json!({ "code": "not-vpn" }),
            },
        );
        app.wait_for("id:vpn-scan-qr-error").unwrap();
        app.wait_for(&button("Scan again")).unwrap();
        app.press(&button("Scan again")).unwrap();
        app.wait_for("id:vpn-qr-viewfinder").unwrap();

        // Scanning a valid VPN QR code automatically transitions to the server picker.
        let viewfinder_id = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|node| node.test_id.as_deref() == Some("vpn-qr-viewfinder"))
            .expect("remounted viewfinder node")
            .id;
        app.engine().control().dispatch_event(
            viewfinder_id,
            nsh_core::EventKind::NativeEvent,
            nsh_core::EventPayload::Native {
                name: "code".into(),
                data: serde_json::json!({ "code": "vless://synthetic@example.invalid:443" }),
            },
        );
        app.wait_for_gone("id:vpn-scan-qr", nsh_testing::WAIT)
            .unwrap();
        app.wait_for("id:vpn-server-picker").unwrap();
        assert_eq!(sent(&app), "Sent: ImportText(bad), ImportText(ok)");

        // Close server picker, reopen scanner, and verify Cancel closes it.
        app.press(&format!("id:vpn-server-picker >> {}", button("Cancel")))
            .unwrap();
        app.wait_for_gone("id:vpn-server-picker", nsh_testing::WAIT)
            .unwrap();
        press_button(&mut app, "Reopen");
        app.wait_for("id:vpn-scan-qr").unwrap();
        app.press(&format!("id:vpn-scan-qr >> {}", button("Cancel")))
            .unwrap();
        app.wait_for_gone("id:vpn-scan-qr", nsh_testing::WAIT)
            .unwrap();
    }
}
