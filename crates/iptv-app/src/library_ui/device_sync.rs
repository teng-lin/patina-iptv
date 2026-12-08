//! Device Sync overlay screen for accountless peer-to-peer playlist and
//! watch-history sync.
//!
//! Pure view over [`DeviceSyncStore`] — holds no `Ui`, no runtime references,
//! and no sibling feature imports.

use nsh_core::{
    element::{AccessibilityRole, AccessibilityState, ImageSrc, element_ref, input, svg},
    prelude::*,
};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::MEDIUM;
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::setup_view;
use crate::kit::ui_kit::{self, FocusScroll};
use crate::stores::device_sync::{
    DeviceSyncStore, SyncAction, SyncCategory, SyncFailure, SyncFocus, SyncMode, SyncNotice,
    SyncPhase,
};
use crate::theme::{LIST_TEXT, RADIUS, RESTING_ALPHA};
use crate::tint;

const QR_CARD_BG: u32 = 0xFFFFFF;
const QR_SIZE: f32 = 220.0;
const QR_SIZE_TV: f32 = 280.0;
const CARD_BORDER_WHITE: u32 = 0xFFFFFF;

pub(crate) fn layer(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.is_open(),
        move || screen(store, kit, touch, covered),
    )
}

fn screen(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let size = Scale::new();
    let scrolling = FocusScroll::new();
    let reveal = move || kit.keys_shown() && store.reveal();

    let intro = view()
        .gap(move || size.px(20.0))
        .child(setup_view::intro(
            size,
            move || tr("Sync devices"),
            move || {
                tr(
                    "Share playlists, favorites, and watch history directly between your devices without an account.",
                )
            },
        ))
        .child(scope_section(store, kit, touch, size, scrolling, reveal));

    let content = view()
        .gap(move || size.px(16.0))
        .child(status_banner(store, kit, size))
        .child(peers_section(store, kit, touch, size, scrolling, reveal))
        .child(mode_tabs(store, kit, touch, size, scrolling, reveal))
        .child(active_mode_card(store, kit, touch, size, scrolling, reveal))
        .child(view().flex_row().child(scrolling.control(
            ui_kit::button_kit(
                kit,
                touch,
                size,
                move || tr("Close"),
                move || store.focus() == SyncFocus::Close,
                move || store.close(),
            ),
            move || reveal() && store.focus() == SyncFocus::Close,
        )));

    setup_view::frame_kit(
        kit,
        size,
        move || tr("Sync devices"),
        scrolling,
        setup_view::columns(size, intro, content),
    )
    .test_id("device-sync-screen")
    .accessibility_elements_hidden(covered)
}

fn scope_section(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    view()
        .gap(move || size.px(10.0))
        .child(
            ui_kit::body(size, move || tr("Choose what to sync"))
                .font_weight(MEDIUM)
                .text_color(rgb(LIST_TEXT)),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(8.0))
                .child(
                    scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || {
                                toggle_label(tr("Playlists and logins"), store.scope().playlists)
                            },
                            move || store.focus() == SyncFocus::TogglePlaylists,
                            move || store.perform(SyncAction::ToggleScope(SyncCategory::Playlists)),
                        )
                        .role(AccessibilityRole::Checkbox)
                        .accessibility_state(move || AccessibilityState {
                            checked: Some(checked(store.scope().playlists)),
                            ..Default::default()
                        }),
                        move || reveal() && store.focus() == SyncFocus::TogglePlaylists,
                    ),
                )
                .child(
                    scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || {
                                toggle_label(
                                    tr("Favorites and groups"),
                                    store.scope().favorites_and_organization,
                                )
                            },
                            move || store.focus() == SyncFocus::ToggleFavorites,
                            move || store.perform(SyncAction::ToggleScope(SyncCategory::Favorites)),
                        )
                        .role(AccessibilityRole::Checkbox)
                        .accessibility_state(move || AccessibilityState {
                            checked: Some(checked(store.scope().favorites_and_organization)),
                            ..Default::default()
                        }),
                        move || reveal() && store.focus() == SyncFocus::ToggleFavorites,
                    ),
                )
                .child(
                    scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || toggle_label(tr("Watch history"), store.scope().watch_history),
                            move || store.focus() == SyncFocus::ToggleHistory,
                            move || store.perform(SyncAction::ToggleScope(SyncCategory::History)),
                        )
                        .role(AccessibilityRole::Checkbox)
                        .accessibility_state(move || AccessibilityState {
                            checked: Some(checked(store.scope().watch_history)),
                            ..Default::default()
                        }),
                        move || reveal() && store.focus() == SyncFocus::ToggleHistory,
                    ),
                ),
        )
}

fn mode_tabs(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Tablist)
        .flex_row()
        .flex_wrap()
        .gap(move || size.px(8.0))
        .child(
            scrolling.control(
                ui_kit::tab_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Show pairing code"),
                    move || store.mode() == SyncMode::Share,
                    move || store.focus() == SyncFocus::ModeShare,
                    move || store.perform(SyncAction::SetMode(SyncMode::Share)),
                )
                .test_id("sync-tab-share"),
                move || reveal() && store.focus() == SyncFocus::ModeShare,
            ),
        )
        .child(
            scrolling.control(
                ui_kit::tab_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Enter pairing code"),
                    move || store.mode() == SyncMode::Connect,
                    move || store.focus() == SyncFocus::ModeConnect,
                    move || store.perform(SyncAction::SetMode(SyncMode::Connect)),
                )
                .test_id("sync-tab-connect"),
                move || reveal() && store.focus() == SyncFocus::ModeConnect,
            ),
        )
}

fn active_mode_card(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    dynamic(move || match store.mode() {
        SyncMode::Share => host_card(store, kit, touch, size, scrolling, reveal),
        SyncMode::Connect => connect_card(store, kit, touch, size, scrolling, reveal),
    })
}

fn host_card(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    let host_focused = move || store.focus() == SyncFocus::HostAction;
    let copy_focused = move || store.focus() == SyncFocus::CopyCode;
    let share_focused = move || store.focus() == SyncFocus::ShareCode;
    let qr_focused = move || store.focus() == SyncFocus::ToggleQr;

    view()
        .rounded(px(RADIUS))
        .p(move || size.px(16.0))
        .gap(move || size.px(12.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
        .child(ui_kit::body(size, move || match store.phase() {
            SyncPhase::Hosting { .. } if store.ui_state().show_qr => tr(
                "Sync works both ways. Scan this QR code from your phone or tablet, or copy or share the pairing code.",
            ),
            SyncPhase::Hosting { .. } => tr(
                "Sync works both ways. Copy or share this pairing code, or show the QR code to scan from your phone or tablet.",
            ),
            _ => tr(
                "Sync works both ways. On a TV, start pairing here to show a QR code, then scan it from your phone or tablet.",
            ),
        }))
        .child(view().flex_row().flex_wrap().gap(move || size.px(10.0)).child(
            scrolling.control(
                setup_view::primary_kit(
                    kit,
                    touch,
                    size,
                    move || match store.phase() {
                        SyncPhase::StartingHost | SyncPhase::Hosting { .. } => tr("Stop sharing"),
                        SyncPhase::Connecting => tr("Cancel"),
                        _ => tr("Start sharing"),
                    },
                    host_focused,
                    move || store.perform(SyncAction::ToggleHost),
                ),
                move || reveal() && host_focused(),
            ),
        ))
        .child(when(
            move || matches!(store.phase(), SyncPhase::Hosting { .. }),
            move || {
                view()
                    .gap(move || size.px(12.0))
                    .child(when(
                        move || store.ui_state().show_qr,
                        move || qr_code_panel(store, size),
                    ))
                    .child(
                        view()
                            .selectable(true)
                            .rounded(px(RADIUS))
                            .p(move || size.px(12.0))
                            .border_1()
                            .border_color(tint(CARD_BORDER_WHITE, RESTING_ALPHA * 2))
                            .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                            .child(
                                ui_kit::caption(size, move || match store.phase() {
                                    SyncPhase::Hosting { ticket, .. } => ticket,
                                    _ => String::new(),
                                })
                                .text_color(rgb(LIST_TEXT))
                                .test_id("sync-ticket"),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .gap(move || size.px(10.0))
                            .child(scrolling.control(
                                ui_kit::button_kit(
                                    kit,
                                    touch,
                                    size,
                                    move || {
                                        if store.ui_state().copied {
                                            tr("Copied")
                                        } else {
                                            tr("Copy code")
                                        }
                                    },
                                    copy_focused,
                                    move || store.perform(SyncAction::CopyCode),
                                )
                                .test_id("sync-copy-code"),
                                move || reveal() && copy_focused(),
                            ))
                            .child(when(
                                move || store.ui_state().share_available,
                                move || {
                                    scrolling.control(
                                        ui_kit::button_kit(
                                            kit,
                                            touch,
                                            size,
                                            move || tr("Share code"),
                                            share_focused,
                                            move || store.perform(SyncAction::ShareCode),
                                        )
                                        .test_id("sync-share-code"),
                                        move || reveal() && share_focused(),
                                    )
                                },
                            ))
                            .child(when(
                                move || store.qr_svg().is_some(),
                                move || {
                                    scrolling.control(
                                        ui_kit::button_kit(
                                            kit,
                                            touch,
                                            size,
                                            move || {
                                                if store.ui_state().show_qr {
                                                    tr("Hide QR code")
                                                } else {
                                                    tr("Show QR code")
                                                }
                                            },
                                            qr_focused,
                                            move || store.perform(SyncAction::ToggleQr),
                                        )
                                        .accessibility_state(move || AccessibilityState {
                                            expanded: Some(store.ui_state().show_qr),
                                            ..Default::default()
                                        })
                                        .test_id("sync-toggle-qr"),
                                        move || reveal() && qr_focused(),
                                    )
                                },
                            )),
                    )
                    .child(ui_kit::caption(size, move || {
                        tr("Anyone with this code can access your synced playlists and logins. Expires in 5 minutes.")
                    }))
            },
        ))
}

fn qr_code_panel(store: DeviceSyncStore, size: Scale) -> impl IntoElement {
    dynamic(move || {
        let Some(markup) = store.qr_svg() else {
            return view();
        };
        view()
            .gap(move || size.px(8.0))
            .items_start()
            .child(
                view()
                    .test_id("sync-qr-code")
                    .role(AccessibilityRole::Image)
                    .accessible(true)
                    .label(move || tr("Pairing QR code"))
                    .rounded(px(RADIUS))
                    .p(move || size.px(10.0))
                    .bg(rgb(QR_CARD_BG))
                    .child(svg(ImageSrc::svg_markup(&markup)).size(move || {
                        size.px(if store.ui_state().is_tv {
                            QR_SIZE_TV
                        } else {
                            QR_SIZE
                        })
                    })),
            )
            .child(ui_kit::caption(size, move || {
                tr("Scan this QR code from Patina on your phone or tablet.")
            }))
    })
}

fn connect_card(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    let scan_focused = move || store.focus() == SyncFocus::ScanQr;
    let paste_focused = move || store.focus() == SyncFocus::PasteCode;
    let input_focused = move || store.focus() == SyncFocus::TicketInput;
    let connect_focused = move || store.focus() == SyncFocus::ConnectAction;
    let field_ref = element_ref();
    crate::kit::input::bind_field_focus(field_ref, move || store.editing());

    view()
        .rounded(px(RADIUS))
        .p(move || size.px(16.0))
        .gap(move || size.px(12.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
        .child(ui_kit::body(size, move || {
            if store.ui_state().camera_available {
                tr("Scan the QR code or paste the pairing code from your other device.")
            } else {
                tr("Paste the pairing code from your other device to connect and sync.")
            }
        }))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(move || size.px(10.0))
                .child(when(
                    move || store.ui_state().camera_available,
                    move || {
                        scrolling.control(
                            ui_kit::button_kit(
                                kit,
                                touch,
                                size,
                                move || {
                                    if store.ui_state().scanning_qr {
                                        tr("Reading QR code…")
                                    } else {
                                        tr("Scan QR code")
                                    }
                                },
                                scan_focused,
                                move || store.perform(SyncAction::ScanQr),
                            )
                            .accessibility_state(move || {
                                let scanning = store.ui_state().scanning_qr;
                                AccessibilityState {
                                    busy: scanning,
                                    disabled: scanning,
                                    ..Default::default()
                                }
                            })
                            .test_id("sync-scan-qr"),
                            move || reveal() && scan_focused(),
                        )
                    },
                ))
                .child(
                    scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Paste code"),
                            paste_focused,
                            move || store.perform(SyncAction::PasteCode),
                        )
                        .test_id("sync-paste-code"),
                        move || reveal() && paste_focused(),
                    ),
                ),
        )
        .child(
            scrolling.control(
                view().child(
                    ui_kit::field(size, input())
                        .element_ref(&field_ref)
                        .test_id("sync-ticket-input")
                        .label(move || tr("Paste pairing code"))
                        .placeholder(move || tr("Paste pairing code"))
                        .value(move || store.ticket_input())
                        .on_focus(move || store.perform(SyncAction::BeginEditing))
                        .on_blur(move || store.perform(SyncAction::EndEditing))
                        .on_change(move |text: &str| store.set_ticket_input(text.to_owned()))
                        .on_submit(move |_: &str| store.perform(SyncAction::ConnectOrCancel))
                        .auto_capitalize(AutoCapitalize::None)
                        .auto_correct(false)
                        .border_1()
                        .border_color(move || ui_kit::field_border_on(kit, input_focused()))
                        .bg(move || ui_kit::field_fill_on(kit, input_focused())),
                ),
                move || reveal() && input_focused(),
            ),
        )
        .child(view().flex_row().child(scrolling.control(
            setup_view::primary_kit(
                kit,
                touch,
                size,
                move || match store.phase() {
                    SyncPhase::Connecting => tr("Cancel"),
                    _ => tr("Connect and sync"),
                },
                connect_focused,
                move || store.perform(SyncAction::ConnectOrCancel),
            ),
            move || reveal() && connect_focused(),
        )))
}

fn peers_section(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    dynamic(move || {
        let peers = store.peers();
        if peers.is_empty() {
            return view();
        }
        let mut list = view().gap(move || size.px(8.0)).child(
            ui_kit::body(size, move || tr("Paired devices"))
                .font_weight(MEDIUM)
                .text_color(rgb(LIST_TEXT)),
        );
        for peer in peers {
            let peer_id = stored(peer.endpoint_id);
            let name = peer.device_name;
            list = list.child(
                view()
                    .rounded(px(RADIUS))
                    .p(move || size.px(10.0))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(move || size.px(10.0))
                    .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                    .child(ui_kit::body(size, move || name.clone()).text_color(rgb(LIST_TEXT)))
                    .child(scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Sync now"),
                            move || {
                                peer_id.with(|id| {
                                    matches!(store.focus(), SyncFocus::PeerSync(ref cur) if cur == id)
                                })
                            },
                            move || peer_id.with(|id| store.sync_peer(id)),
                        ),
                        move || {
                            reveal()
                                && peer_id.with(|id| {
                                    matches!(store.focus(), SyncFocus::PeerSync(ref cur) if cur == id)
                                })
                        },
                    ))
                    .child(scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Remove"),
                            move || {
                                peer_id.with(|id| {
                                    matches!(store.focus(), SyncFocus::PeerRemove(ref cur) if cur == id)
                                })
                            },
                            move || peer_id.with(|id| store.remove_peer(id.clone())),
                        ),
                        move || {
                            reveal()
                                && peer_id.with(|id| {
                                    matches!(store.focus(), SyncFocus::PeerRemove(ref cur) if cur == id)
                                })
                        },
                    )),
            );
        }
        list
    })
}

fn status_banner(store: DeviceSyncStore, kit: Kit, size: Scale) -> impl IntoElement {
    dynamic(move || {
        if let Some(notice) = store.notice() {
            let mut banner = view()
                .test_id("sync-status")
                .rounded(px(RADIUS))
                .p(move || size.px(12.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)));
            if notice.is_error() {
                banner = banner.role(AccessibilityRole::Alert).child(
                    ui_kit::body(size, move || notice_text(notice)).text_color(rgb(ui_kit::ERROR)),
                );
            } else {
                banner = banner.child(
                    ui_kit::body(size, move || notice_text(notice)).text_color(rgb(LIST_TEXT)),
                );
            }
            return banner;
        }
        match store.phase() {
            SyncPhase::Idle | SyncPhase::Hosting { .. } => view(),
            SyncPhase::StartingHost => view()
                .test_id("sync-status")
                .rounded(px(RADIUS))
                .p(move || size.px(12.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(ui_kit::body(size, move || tr("Starting device sync…"))),
            SyncPhase::Connecting => view()
                .test_id("sync-status")
                .rounded(px(RADIUS))
                .p(move || size.px(12.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(ui_kit::body(size, move || tr("Connecting to device…"))),
            SyncPhase::Completed { peer_name, summary } => {
                let playlists = summary.sources_added + summary.sources_updated;
                let favorites = summary.favorites_added
                    + summary.overlays_merged
                    + summary.custom_groups_merged;
                let history = summary.history_merged + summary.vod_progress_merged;
                view()
                    .test_id("sync-status")
                    .rounded(px(RADIUS))
                    .p(move || size.px(12.0))
                    .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                    .child(ui_kit::body(size, move || {
                        trf(
                            "Synced with {device}: {playlists} playlists, {favorites} favorites, {history} history items.",
                            &[
                                ("device", (&peer_name).into()),
                                ("playlists", playlists.into()),
                                ("favorites", favorites.into()),
                                ("history", history.into()),
                            ],
                        )
                    }))
            }
            SyncPhase::Failed(failure) => view()
                .test_id("sync-status")
                .role(AccessibilityRole::Alert)
                .rounded(px(RADIUS))
                .p(move || size.px(12.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(
                    ui_kit::body(size, move || failure_text(failure))
                        .text_color(rgb(ui_kit::ERROR)),
                ),
        }
    })
}

fn notice_text(notice: SyncNotice) -> &'static str {
    match notice {
        SyncNotice::CodeCopied => tr("Pairing code copied to clipboard."),
        SyncNotice::CopyFailed => tr("Could not copy pairing code to clipboard."),
        SyncNotice::CodeShared => tr("Pairing code shared."),
        SyncNotice::CodePasted => tr("Pairing code pasted from clipboard."),
        SyncNotice::CodeScanned => tr("QR code scanned. Press Connect and sync to continue."),
        SyncNotice::ClipboardEmpty => tr("Clipboard is empty."),
        SyncNotice::ScanningQr => tr("Reading QR code…"),
        SyncNotice::QrNoCodeFound => tr("No Patina pairing QR code was found in that photo."),
        SyncNotice::QrCameraDenied => tr("Camera permission is needed to scan a QR code."),
        SyncNotice::QrCameraUnavailable => tr("No camera is available on this device."),
        SyncNotice::QrScanFailed => tr("Could not scan QR code. Try again or paste the code."),
    }
}

fn failure_text(failure: SyncFailure) -> &'static str {
    match failure {
        SyncFailure::EmptyScope => tr("Select at least one item to sync."),
        SyncFailure::InvalidTicket => tr("That pairing code is not valid."),
        SyncFailure::PeerNotFound => tr("Paired device was not found."),
        SyncFailure::Unauthorized => tr("The other device rejected the pairing code."),
        SyncFailure::NoCommonCategories => {
            tr("No selected sync categories match the other device.")
        }
        SyncFailure::IncompatibleProtocol => tr("Update Patina on both devices before syncing."),
        SyncFailure::Timeout => {
            tr("Sync timed out. Open Sync devices on the other device and try again.")
        }
        SyncFailure::ConnectionFailed => {
            tr("Could not connect. Open Sync devices on the other device and try again.")
        }
        SyncFailure::LibraryReadFailed => tr("Could not read local library."),
        SyncFailure::LibrarySaveFailed => tr("Could not save synced data."),
        SyncFailure::Interrupted => tr("Sync task was interrupted."),
    }
}

fn checked(on: bool) -> nsh_core::Checked {
    if on {
        nsh_core::Checked::True
    } else {
        nsh_core::Checked::False
    }
}

fn toggle_label(label: &str, enabled: bool) -> String {
    if enabled {
        format!("✓ {label}")
    } else {
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_notice_and_toggle_helpers_cover_every_variant() {
        let failures = [
            SyncFailure::EmptyScope,
            SyncFailure::InvalidTicket,
            SyncFailure::PeerNotFound,
            SyncFailure::Unauthorized,
            SyncFailure::NoCommonCategories,
            SyncFailure::IncompatibleProtocol,
            SyncFailure::Timeout,
            SyncFailure::ConnectionFailed,
            SyncFailure::LibraryReadFailed,
            SyncFailure::LibrarySaveFailed,
            SyncFailure::Interrupted,
        ];
        for failure in failures {
            assert!(!failure_text(failure).is_empty(), "{failure:?}");
        }
        let notices = [
            SyncNotice::CodeCopied,
            SyncNotice::CopyFailed,
            SyncNotice::CodeShared,
            SyncNotice::CodePasted,
            SyncNotice::CodeScanned,
            SyncNotice::ClipboardEmpty,
            SyncNotice::ScanningQr,
            SyncNotice::QrNoCodeFound,
            SyncNotice::QrCameraDenied,
            SyncNotice::QrCameraUnavailable,
            SyncNotice::QrScanFailed,
        ];
        for notice in notices {
            assert!(!notice_text(notice).is_empty(), "{notice:?}");
        }
        assert!(!SyncNotice::CodeCopied.is_error());
        assert!(SyncNotice::QrNoCodeFound.is_error());
        assert_eq!(checked(true), nsh_core::Checked::True);
        assert_eq!(checked(false), nsh_core::Checked::False);
        assert_eq!(toggle_label("Watch history", true), "✓ Watch history");
        assert_eq!(toggle_label("Watch history", false), "Watch history");
    }
}
