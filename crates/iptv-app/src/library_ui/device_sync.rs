//! Device Sync overlay screen for accountless peer-to-peer playlist and
//! watch-history sync.
//!
//! Pure view over [`DeviceSyncStore`] — holds no `Ui`, no runtime references,
//! and no sibling feature imports.

use nsh_core::{
    element::{AccessibilityRole, AccessibilityState, element_ref, input},
    prelude::*,
};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::MEDIUM;
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::setup_view;
use crate::kit::ui_kit::{self, FocusScroll};
use crate::stores::device_sync::{DeviceSyncStore, SyncFailure, SyncFocus, SyncPhase};
use crate::theme::{LIST_TEXT, RADIUS};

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
    let intro = setup_view::intro(
        size,
        move || tr("Sync devices"),
        move || {
            tr(
                "Share playlists, favorites, and watch history directly between your devices without an account.",
            )
        },
    );

    let content = view()
        .gap(move || size.px(14.0))
        .child(scope_section(store, kit, touch, size, scrolling, reveal))
        .child(host_section(store, kit, touch, size, scrolling, reveal))
        .child(connect_section(store, kit, touch, size, scrolling, reveal))
        .child(peers_section(store, kit, touch, size, scrolling, reveal))
        .child(status_banner(store, kit, size))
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
        .gap(move || size.px(8.0))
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
                            move || store.toggle_playlists(),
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
                            move || store.toggle_favorites(),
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
                            move || store.toggle_history(),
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

fn host_section(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    let host_focused = move || store.focus() == SyncFocus::HostAction;
    view()
        .gap(move || size.px(10.0))
        .child(
            ui_kit::body(size, move || tr("Share from this device"))
                .font_weight(MEDIUM)
                .text_color(rgb(LIST_TEXT)),
        )
        .child(view().flex_row().child(scrolling.control(
            setup_view::primary_kit(
                kit,
                touch,
                size,
                move || match store.phase() {
                    SyncPhase::StartingHost | SyncPhase::Hosting { .. } => tr("Stop sharing"),
                    _ => tr("Start sharing"),
                },
                host_focused,
                move || store.toggle_host(),
            ),
            move || reveal() && host_focused(),
        )))
        .child(when(
            move || matches!(store.phase(), SyncPhase::Hosting { .. }),
            move || {
                view()
                    .rounded(px(RADIUS))
                    .p(move || size.px(12.0))
                    .gap(move || size.px(6.0))
                    .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                    .child(
                        ui_kit::body(size, move || {
                            tr("Enter this pairing code on your other device to connect and sync.")
                        })
                        .text_color(rgb(LIST_TEXT)),
                    )
                    .child(
                        ui_kit::body(size, move || match store.phase() {
                            SyncPhase::Hosting { ticket, .. } => ticket,
                            _ => String::new(),
                        })
                        .test_id("sync-ticket"),
                    )
            },
        ))
}

fn connect_section(
    store: DeviceSyncStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: FocusScroll,
    reveal: impl Fn() -> bool + Copy + 'static,
) -> View {
    let input_focused = move || store.focus() == SyncFocus::TicketInput;
    let connect_focused = move || store.focus() == SyncFocus::ConnectAction;
    let field_ref = element_ref();
    crate::kit::input::bind_field_focus(field_ref, move || store.editing());

    view()
        .gap(move || size.px(10.0))
        .child(
            ui_kit::body(size, move || tr("Connect to another device"))
                .font_weight(MEDIUM)
                .text_color(rgb(LIST_TEXT)),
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
                        .on_focus(move || store.begin_editing())
                        .on_blur(move || store.end_editing())
                        .on_change(move |text: &str| store.set_ticket_input(text.to_owned()))
                        .on_submit(move |_: &str| store.connect_or_cancel())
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
                move || store.connect_or_cancel(),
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
                    .items_center()
                    .gap(move || size.px(10.0))
                    .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                    .child(ui_kit::body(size, move || name.clone()))
                    .child(scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Sync now"),
                            move || {
                                peer_id
                                    .with(|id| matches!(store.focus(), SyncFocus::PeerSync(ref cur) if cur == id))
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
    dynamic(move || match store.phase() {
        SyncPhase::Idle | SyncPhase::Hosting { .. } => view(),
        SyncPhase::StartingHost => view()
            .test_id("sync-status")
            .rounded(px(RADIUS))
            .p(move || size.px(12.0))
            .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
            .child(ui_kit::body(size, move || tr("Starting device sync…"))),
        SyncPhase::Connecting => view()
            .test_id("sync-status")
            .rounded(px(RADIUS))
            .p(move || size.px(12.0))
            .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
            .child(ui_kit::body(size, move || tr("Connecting to device…"))),
        SyncPhase::Completed { peer_name, summary } => {
            let playlists = summary.sources_added + summary.sources_updated;
            let favorites =
                summary.favorites_added + summary.overlays_merged + summary.custom_groups_merged;
            let history = summary.history_merged + summary.vod_progress_merged;
            view()
                .test_id("sync-status")
                .rounded(px(RADIUS))
                .p(move || size.px(12.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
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
            .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
            .child(
                ui_kit::body(size, move || failure_text(failure)).text_color(rgb(ui_kit::ERROR)),
            ),
    })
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
        SyncFailure::Timeout => tr("Sync timed out waiting for the other device."),
        SyncFailure::ConnectionFailed => tr("Could not connect to the other device."),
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
    fn failure_messages_and_toggle_helpers_cover_every_variant() {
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
        assert_eq!(checked(true), nsh_core::Checked::True);
        assert_eq!(checked(false), nsh_core::Checked::False);
        assert_eq!(toggle_label("Watch history", true), "✓ Watch history");
        assert_eq!(toggle_label("Watch history", false), "Watch history");
    }
}
