//! View for the startup library-recovery screen (`startup_view.rs`).

use iptv_presentation::library_recovery::{
    Action as RecoveryAction, Cause as RecoveryCause, ConfirmChoice, Recovery, Retry,
};

use super::startup_view::{Cause, Notice};
use crate::kit::facts::{Kit, TouchHook};
use crate::stores::chrome::ChromeStore;

pub(crate) fn store_failure_layer(
    chrome: ChromeStore,
    kit: Kit,
    touch: TouchHook,
) -> impl nsh_core::prelude::IntoElement {
    use crate::kit::fonts::MEDIUM;
    use crate::kit::i18n::tr;
    use crate::{kit::scale::Scale, kit::setup_view, kit::ui_kit};
    use nsh_core::prelude::*;

    let size = Scale::new();
    let scrolling = chrome.store_failure_scroll();
    let controls = move || {
        chrome
            .store_startup_failure()
            .map(|failure| failure.controls)
    };
    let key_message = move || match chrome.store_startup_failure()?.cause {
        Cause::LinuxLibraryKey { message, .. } => Some(message),
        _ => None,
    };
    let retry = move || controls().map_or(Retry::Unavailable, Recovery::retry);
    let expanded = move || controls().is_some_and(Recovery::details);
    let working = move || controls().is_some_and(Recovery::working);
    let confirming = move || controls().and_then(Recovery::confirming_start_fresh);
    let cause_kind = move || controls().map(Recovery::cause);
    let has_action =
        move |action| controls().is_some_and(|controls| controls.actions().contains(&action));
    let focus_at = move |action| {
        chrome.keys_shown()
            && confirming().is_none()
            && controls().is_some_and(|controls| controls.focus() == action)
    };
    let confirm_focus = move |choice| chrome.keys_shown() && confirming() == Some(choice);
    when(
        move || controls().is_some(),
        move || {
            let intro = setup_view::intro(
                size,
                move || {
                    tr(if cause_kind() == Some(RecoveryCause::NewerSchema) {
                        "Update Patina to open your library"
                    } else {
                        "Patina can’t open your library"
                    })
                },
                move || {
                    if let Some(reason) = key_message() {
                        return tr(reason);
                    }
                    tr(match cause_kind() {
                        Some(RecoveryCause::NewerSchema) => {
                            "This library was opened by a newer version of Patina."
                        }
                        Some(RecoveryCause::Corrupt) => {
                            "The saved library file is damaged and can’t be read."
                        }
                        Some(RecoveryCause::KeyUnavailable) => {
                            "Patina couldn’t unlock your library from the device’s credential store."
                        }
                        _ if retry() != Retry::Unavailable => {
                            "The device’s storage was unavailable when Patina started."
                        }
                        _ => "Patina couldn’t read the saved library.",
                    })
                },
            );
            let confirm_fresh_card = move || {
                let cancel_focused = move || confirm_focus(ConfirmChoice::Cancel);
                let fresh_focused = move || confirm_focus(ConfirmChoice::StartFresh);
                view()
                    .test_id("store-recovery-confirm-fresh")
                    .role(AccessibilityRole::Alert)
                    .p(move || size.px(16.0))
                    .gap(move || size.px(12.0))
                    .rounded(px(crate::theme::RADIUS))
                    .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                    .child(
                        ui_kit::body(size, move || tr("Start with an empty library?"))
                            .font_weight(MEDIUM)
                            .text_color(rgb(crate::theme::BRIGHT_TEXT)),
                    )
                    .child(ui_kit::body(size, move || {
                        tr(
                            "Your current library will be kept in a backup folder; the app will start empty. \
                             Your app settings and device credentials will be kept, and you can add your playlists again.",
                        )
                    }))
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
                                        move || tr("Cancel"),
                                        cancel_focused,
                                        move || (chrome.hooks().recovery_cancel_fresh)(),
                                    )
                                    .test_id("store-recovery-cancel-fresh")
                                    .accessibility_state(move || AccessibilityState {
                                        disabled: working(),
                                        ..Default::default()
                                    }),
                                    cancel_focused,
                                ),
                            )
                            .child(
                                scrolling.control(
                                    setup_view::primary_kit(
                                        kit,
                                        touch,
                                        size,
                                        move || tr("Start fresh"),
                                        fresh_focused,
                                        move || (chrome.hooks().recovery_confirm_fresh)(),
                                    )
                                    .test_id("store-recovery-confirm-fresh-button")
                                    .accessibility_state(move || AccessibilityState {
                                        disabled: working(),
                                        ..Default::default()
                                    }),
                                    fresh_focused,
                                ),
                            ),
                    )
            };
            let instructions = move || {
                tr(match cause_kind() {
                    Some(RecoveryCause::NewerSchema) => {
                        "Install the same version you last used, or a newer one, then reopen Patina."
                    }
                    Some(RecoveryCause::Corrupt) if has_action(RecoveryAction::RestoreBackup) => {
                        "Restore a Patina backup, or start fresh with an empty library. \
                         Starting fresh keeps your app settings and device credentials and \
                         moves the unreadable library file into a recovery folder."
                    }
                    Some(RecoveryCause::Corrupt) => {
                        "Start fresh with an empty library. Starting fresh keeps your \
                         app settings and device credentials and moves the unreadable \
                         library file into a recovery folder."
                    }
                    Some(RecoveryCause::RestartRequired) => {
                        "Unlock the device, check file permissions, then reopen Patina."
                    }
                    Some(RecoveryCause::KeyUnavailable) if retry() != Retry::Unavailable => {
                        "Unlock the device and check that Patina can access the system \
                         credential store, then try again. Your saved library has not \
                         been changed."
                    }
                    _ if retry() != Retry::Unavailable => {
                        "Unlock the device and check that Patina has access to storage \
                         and enough free space. Then try again."
                    }
                    _ => "Open the details to see what prevented Patina from loading your library.",
                })
            };
            let content = view()
                .gap(move || size.px(14.0))
                .child(when(
                    move || has_action(RecoveryAction::UseFileKey),
                    move || setup_view::paragraph(size, file_key_warning),
                ))
                .child(when(
                    move || key_message().is_none(),
                    move || setup_view::paragraph(size, instructions),
                ))
                .child(
                    when(move || confirming().is_some(), confirm_fresh_card).otherwise(move || {
                        action_buttons(
                            chrome,
                            (kit, touch),
                            size,
                            scrolling,
                            retry,
                            expanded,
                            working,
                            has_action,
                            focus_at,
                        )
                    }),
                )
                .child(when(
                    move || retry() == Retry::Failed,
                    move || {
                        ui_kit::body(size, tr("Patina still can’t open your library."))
                            .role(AccessibilityRole::Alert)
                            .text_color(rgb(ui_kit::ERROR))
                    },
                ))
                .child(failure_notice(chrome, size))
                .child(when(expanded, move || failure_details(chrome, kit, size)));
            setup_view::frame_kit(
                kit,
                size,
                move || tr("Library recovery"),
                scrolling,
                setup_view::columns(size, intro, content),
            )
            .test_id("store-startup-failure")
            .accessibility_elements_hidden(move || (chrome.hooks().recovery_covered)())
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn action_buttons(
    chrome: ChromeStore,
    (kit, touch): (Kit, TouchHook),
    scale: crate::kit::scale::Scale,
    scrolling: crate::kit::ui_kit::FocusScroll,
    retry: impl Fn() -> Retry + Copy + 'static,
    expanded: impl Fn() -> bool + Copy + 'static,
    working: impl Fn() -> bool + Copy + 'static,
    has_action: impl Fn(RecoveryAction) -> bool + Copy + 'static,
    focus_at: impl Fn(RecoveryAction) -> bool + Copy + 'static,
) -> nsh_core::prelude::View {
    use crate::kit::i18n::tr;
    use crate::{kit::setup_view, kit::ui_kit};
    use nsh_core::prelude::*;

    let retry_focused = move || focus_at(RecoveryAction::Retry);
    let restore_focused = move || focus_at(RecoveryAction::RestoreBackup);
    let fresh_focused = move || focus_at(RecoveryAction::StartFresh);
    let file_key_focused = move || focus_at(RecoveryAction::UseFileKey);
    let details_focused = move || focus_at(RecoveryAction::Details);
    let controls = move || {
        chrome
            .store_startup_failure()
            .map(|failure| failure.controls)
    };
    let restoring = move || controls().is_some_and(Recovery::restoring_backup);
    let starting_fresh = move || controls().is_some_and(Recovery::starting_fresh);

    view()
        .flex_row()
        .flex_wrap()
        .gap(move || scale.px(8.0))
        .child(when(
            move || has_action(RecoveryAction::RestoreBackup),
            move || {
                scrolling.control(
                    setup_view::primary_kit(
                        kit,
                        touch,
                        scale,
                        move || {
                            tr(if restoring() {
                                "Restoring backup…"
                            } else {
                                "Restore backup"
                            })
                        },
                        restore_focused,
                        move || (chrome.hooks().recovery_activate)(RecoveryAction::RestoreBackup),
                    )
                    .test_id("store-recovery-restore")
                    .accessibility_state(move || AccessibilityState {
                        disabled: working(),
                        busy: restoring(),
                        ..Default::default()
                    }),
                    restore_focused,
                )
            },
        ))
        .child(when(
            move || has_action(RecoveryAction::StartFresh),
            move || {
                scrolling.control(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        scale,
                        move || {
                            tr(if starting_fresh() {
                                "Starting fresh…"
                            } else {
                                "Start fresh"
                            })
                        },
                        fresh_focused,
                        move || (chrome.hooks().recovery_activate)(RecoveryAction::StartFresh),
                    )
                    .test_id("store-recovery-start-fresh")
                    .accessibility_state(move || AccessibilityState {
                        disabled: working(),
                        busy: starting_fresh(),
                        ..Default::default()
                    }),
                    fresh_focused,
                )
            },
        ))
        .child(when(
            move || retry() != Retry::Unavailable,
            move || {
                scrolling.control(
                    setup_view::primary_kit(
                        kit,
                        touch,
                        scale,
                        move || {
                            tr(if retry() == Retry::Checking {
                                "Checking library…"
                            } else {
                                "Try again"
                            })
                        },
                        retry_focused,
                        move || (chrome.hooks().recovery_activate)(RecoveryAction::Retry),
                    )
                    .test_id("store-recovery-retry")
                    .accessibility_state(move || AccessibilityState {
                        disabled: working(),
                        busy: retry() == Retry::Checking,
                        ..Default::default()
                    }),
                    retry_focused,
                )
            },
        ))
        .child(when(
            move || has_action(RecoveryAction::UseFileKey),
            move || {
                scrolling.control(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        scale,
                        move || tr("Use a file key"),
                        file_key_focused,
                        move || (chrome.hooks().recovery_activate)(RecoveryAction::UseFileKey),
                    )
                    .test_id("store-recovery-use-file-key")
                    .accessibility_description(file_key_warning)
                    .accessibility_state(move || AccessibilityState {
                        disabled: working(),
                        ..Default::default()
                    }),
                    file_key_focused,
                )
            },
        ))
        .child(
            scrolling.control(
                ui_kit::button_kit(
                    kit,
                    touch,
                    scale,
                    move || {
                        tr(if expanded() {
                            "Hide details"
                        } else {
                            "Show details"
                        })
                    },
                    details_focused,
                    move || (chrome.hooks().recovery_activate)(RecoveryAction::Details),
                )
                .test_id("store-recovery-details-button")
                .accessibility_state(move || AccessibilityState {
                    disabled: working(),
                    expanded: Some(expanded()),
                    ..Default::default()
                }),
                details_focused,
            ),
        )
}

fn file_key_warning() -> &'static str {
    crate::kit::i18n::tr(
        "A file key is stored unencrypted in a 0600 file in Patina’s data folder. \
         Anyone with access to your user account can read this library.",
    )
}

fn failure_notice(
    chrome: ChromeStore,
    scale: crate::kit::scale::Scale,
) -> impl nsh_core::prelude::IntoElement {
    use crate::kit::ui_kit;
    use nsh_core::prelude::*;

    dynamic(move || {
        let notice = chrome
            .store_startup_failure()
            .and_then(|failure| failure.notice)?;
        let message = match notice {
            Notice::Message(reason) => crate::kit::i18n::tr(reason).to_owned(),
            Notice::Rejection(rejection) => {
                crate::kit::backup_words::recovery_rejection_description(rejection)
            }
        };
        Some(
            ui_kit::body(scale, message)
                .test_id("store-recovery-error")
                .role(AccessibilityRole::Alert)
                .text_color(rgb(ui_kit::ERROR)),
        )
    })
}

fn failure_details(
    chrome: ChromeStore,
    kit: Kit,
    scale: crate::kit::scale::Scale,
) -> impl nsh_core::prelude::IntoElement {
    use crate::kit::i18n::{tr, trf};
    use crate::kit::ui_kit;
    use nsh_core::prelude::*;

    dynamic(move || {
        chrome.store_startup_failure().map(|failure| {
            let diagnostic = match &failure.cause {
                Cause::Newer { found, supported } => trf(
                    "Database schema version {found} is newer than this build supports ({supported}).",
                    &[("found", (*found).into()), ("supported", (*supported).into())],
                ),
                Cause::Corrupt => {
                    tr("The library database failed an integrity check after unlocking.")
                        .to_owned()
                }
                Cause::LinuxLibraryKey { message: reason, .. } => tr(reason).to_owned(),
                Cause::KeyUnavailable(reason)
                | Cause::RestartRequired(reason)
                | Cause::Other(reason) => crate::kit::i18n::tr(reason).to_owned(),
            };
            view()
                .test_id("store-recovery-details")
                .p(move || scale.px(14.0))
                .gap(move || scale.px(8.0))
                .rounded(px(crate::theme::RADIUS))
                .bg(move || rgb(kit.with_theme(|t| t.background.window)))
                .child(ui_kit::body(scale, diagnostic))
                .children(
                    (!failure.suppress_path_in_details
                        && !matches!(failure.cause, Cause::Corrupt))
                    .then_some(failure.path.as_ref())
                    .flatten()
                    .into_iter()
                    .map(|path| ui_kit::body(scale, path.display().to_string())),
                )
        })
    })
}
