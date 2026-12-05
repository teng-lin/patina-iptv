//! Startup splash and the recovery screen for a store that failed to open.

use std::rc::Rc;

use iptv_presentation::library_recovery::{
    Action as RecoveryAction, Cause as RecoveryCause, ConfirmChoice, Effect, Recovery, Retry,
};
use nsh_core::prelude::Owner;

use crate::kit::facts::{Kit, TouchHook};
use crate::stores::chrome::ChromeStore;

pub(crate) use crate::kit::ui_kit::APP_NAME;

/// Widest the splash's wordmark is drawn, in dp, on a phone, tablet or
/// desktop window of ordinary size: there it stays a mark in the middle of
/// the screen rather than filling it.
const SPLASH_MAX_WIDTH: f32 = 360.0;
/// Share of a narrow screen's width the wordmark takes (a phone, a small
/// window), where the cap above is not reached.
const SPLASH_WIDTH: f32 = 0.6;
/// Least share of the screen's width the wordmark takes, over the cap: a
/// large screen (1920 dp wide: 450 dp) draws it bigger, as its 360 dp would
/// look lost there. Below about 1540 dp this is under the cap and changes
/// nothing.
const SPLASH_MIN_WIDTH: f32 = 450.0 / 1920.0;
/// Share of a TV's width the wordmark takes (270 dp of an Android TV's
/// 960): seen from the couch the whole screen is in view, so a smaller
/// mark reads as large as the others. A share, so every TV resolution
/// draws it the same.
const SPLASH_TV_WIDTH: f32 = 270.0 / 960.0;

/// Patina's startup splash: its TV wordmark (`host::splash_artwork`), a
/// vector, centered on the default theme's window color. On a TV it takes
/// [`SPLASH_TV_WIDTH`] of the screen; elsewhere its width follows the screen
/// ([`SPLASH_WIDTH`], at most [`SPLASH_MAX_WIDTH`] unless
/// [`SPLASH_MIN_WIDTH`] of a large screen is more). Its height follows its
/// width, so it keeps its shape on every screen and orientation.
pub(crate) fn splash() -> impl nsh_core::prelude::IntoElement {
    use iptv_core::capabilities::FormFactor;
    use nsh_core::platform::Idiom;
    use nsh_core::prelude::*;
    // Android reports the TV idiom with NSH's first environment, before the
    // device observer (which mounts with the app) reports its form factor;
    // a browser TV package is a TV from its build.
    let tv =
        move || idiom() == Idiom::Tv || crate::wiring::device::host().form_factor == FormFactor::Tv;
    let wordmark = || {
        svg(crate::host::splash_artwork())
            .accessible(true)
            .label(APP_NAME)
            .aspect_ratio(710.0 / 390.0)
    };
    view()
        .test_id("startup-splash")
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(crate::tint(
            crate::theme::Theme::default().background.window,
            0xff,
        ))
        .child(dynamic(move || {
            if tv() {
                wordmark().w(percentage(SPLASH_TV_WIDTH)).into_element()
            } else {
                wordmark()
                    .w(percentage(SPLASH_WIDTH))
                    .max_w(px(SPLASH_MAX_WIDTH))
                    .min_w(percentage(SPLASH_MIN_WIDTH))
                    .into_element()
            }
        }))
}

#[derive(Clone, PartialEq, Eq)]
enum Cause {
    Corrupt,
    KeyUnavailable(&'static str),
    Newer { found: u32, supported: u32 },
    RestartRequired(&'static str),
    Other(&'static str),
}

impl Cause {
    fn recovery_cause(&self) -> RecoveryCause {
        match self {
            Self::Corrupt => RecoveryCause::Corrupt,
            Self::KeyUnavailable(_) => RecoveryCause::KeyUnavailable,
            Self::Newer { .. } => RecoveryCause::NewerSchema,
            Self::RestartRequired(_) => RecoveryCause::RestartRequired,
            Self::Other(_) => RecoveryCause::Other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Message(&'static str),
    Rejection(iptv_runtime::backup::error::Rejection),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct StoreFailure {
    path: Option<std::path::PathBuf>,
    suppress_path_in_details: bool,
    cause: Cause,
    controls: Recovery,
    notice: Option<Notice>,
}

fn can_restore_backup() -> bool {
    crate::host::HAS_WORKERS && crate::root::backup::pickers().open
}

pub(crate) fn set_restore_available(owner: Owner, available: bool) {
    if let Some(mut failure) = crate::root::chrome::store_startup_failure_untracked(owner) {
        failure.controls.set_restore_available(available);
        crate::root::chrome::apply(
            owner,
            crate::root::chrome::ChromeCommand::SetStoreStartupFailure(Some(failure)),
        );
    }
}

pub(crate) fn store_failed(
    ui: nsh_core::prelude::Owner,
    path: Option<std::path::PathBuf>,
    error: iptv_runtime::Error,
) {
    store_failed_in(ui, path, false, error);
}

fn store_failed_in(
    owner: Owner,
    path: Option<std::path::PathBuf>,
    suppress_path_in_details: bool,
    error: iptv_runtime::Error,
) {
    let diagnostic = || {
        error
            .unavailable_reason()
            .filter(|reason| iptv_presentation::i18n::is_cataloged(reason))
            .unwrap_or_else(|| crate::kit::i18n::key("The saved library could not be opened"))
    };
    let (cause, retryable) = if let Some((found, supported)) = error.newer_schema() {
        (Cause::Newer { found, supported }, false)
    } else if crate::host::HAS_WORKERS && path.is_some() && error.is_corrupt_database() {
        log::warn!("iptv storage initialization failed: {error:?}");
        (Cause::Corrupt, false)
    } else if error.reopen_reason().is_some() {
        log::warn!("iptv storage initialization failed: {error:?}");
        (Cause::RestartRequired(diagnostic()), false)
    } else if error.is_credential_unavailable() {
        log::warn!("iptv storage initialization failed: {error:?}");
        let reason = error
            .unavailable_reason()
            .filter(|reason| iptv_presentation::i18n::is_cataloged(reason))
            .unwrap_or_else(|| {
                crate::kit::i18n::key(
                    "The saved library could not be unlocked with the key from the credential store.",
                )
            });
        (
            Cause::KeyUnavailable(reason),
            error.retryable_open() || error.is_not_database(),
        )
    } else {
        log::warn!("iptv storage initialization failed: {error:?}");
        (Cause::Other(diagnostic()), error.retryable_open())
    };
    let recovery_cause = cause.recovery_cause();
    let restore_available = can_restore_backup();
    let previous = crate::root::chrome::store_startup_failure_untracked(owner);
    let retrying = previous
        .as_ref()
        .map(|previous| previous.controls)
        .filter(|controls| {
            controls.cause() == recovery_cause && controls.retry() == Retry::Checking
        });
    let mut controls = if let Some(mut controls) = retrying {
        controls.failed(if retryable {
            Retry::Failed
        } else {
            Retry::Unavailable
        });
        controls
    } else {
        Recovery::for_cause(
            recovery_cause,
            if retryable {
                Retry::Ready
            } else {
                Retry::Unavailable
            },
        )
    };
    controls.set_restore_available(restore_available);
    let suppress_path_in_details = suppress_path_in_details || matches!(cause, Cause::Corrupt);
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetStoreStartupFailure(Some(StoreFailure {
            path,
            suppress_path_in_details,
            cause,
            controls,
            notice: None,
        })),
    );
}

fn change_controls(owner: Owner, f: impl FnOnce(&mut Recovery) -> bool) -> bool {
    let Some(mut failure) = crate::root::chrome::store_startup_failure_untracked(owner) else {
        return false;
    };
    let changed = f(&mut failure.controls);
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetStoreStartupFailure(Some(failure)),
    );
    changed
}

fn change_effect(owner: Owner, f: impl FnOnce(&mut Recovery) -> Effect) -> Effect {
    let Some(mut failure) = crate::root::chrome::store_startup_failure_untracked(owner) else {
        return Effect::None;
    };
    let effect = f(&mut failure.controls);
    if effect != Effect::None || failure.controls.confirming_start_fresh().is_some() {
        failure.notice = None;
    }
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetStoreStartupFailure(Some(failure)),
    );
    effect
}

fn finish_work(owner: Owner, notice: Option<Notice>) {
    let Some(mut failure) = crate::root::chrome::store_startup_failure_untracked(owner) else {
        return;
    };
    failure.controls.finish_work();
    failure.notice = notice;
    crate::root::chrome::apply(
        owner,
        crate::root::chrome::ChromeCommand::SetStoreStartupFailure(Some(failure)),
    );
}

fn controls(owner: Owner) -> Option<Recovery> {
    crate::root::chrome::store_startup_failure(owner).map(|failure| failure.controls)
}

fn handle_recovery_store_error(
    ui_owner: Owner,
    owner: &std::rc::Rc<iptv_runtime::Runtime>,
    error: iptv_runtime::Error,
) {
    owner.start_recordings();
    let (path, suppress_path) = crate::root::chrome::store_startup_failure_untracked(ui_owner)
        .map_or((None, false), |failure| {
            (
                failure.path.clone(),
                failure.suppress_path_in_details || matches!(failure.cause, Cause::Corrupt),
            )
        });
    if error.is_credential_unavailable()
        || error.newer_schema().is_some()
        || error.reopen_reason().is_some()
    {
        store_failed_in(ui_owner, path, suppress_path, error);
    } else if error.is_library_not_corrupt() {
        store_failed_in(ui_owner, path, suppress_path, error);
        iptv_runtime::data::retry_startup(owner);
    } else {
        log::warn!("iptv recovery: library recovery failed: {error}");
        finish_work(
            ui_owner,
            Some(Notice::Message(crate::kit::i18n::key(
                "Could not move the damaged library aside",
            ))),
        );
    }
}

pub(crate) fn activate_action(owner: Owner, action: RecoveryAction) {
    let effect = change_effect(owner, |controls| controls.activate(action));
    run_effect(owner, effect);
}

pub(crate) fn cancel_fresh(owner: Owner) {
    change_controls(owner, Recovery::cancel_start_fresh);
}

pub(crate) fn confirm_fresh(owner: Owner) {
    let effect = change_effect(owner, Recovery::confirm_start_fresh);
    run_effect(owner, effect);
}

fn run_effect(ui_owner: Owner, effect: Effect) {
    match effect {
        Effect::None => {}
        Effect::Retry => {
            iptv_runtime::data::retry_startup(&crate::wiring::runtime_owner::runtime());
        }
        Effect::StartFresh => {
            crate::wiring::tasks::spawn_in_app(async move {
                let owner = crate::wiring::runtime_owner::runtime();
                match owner.recover_corrupt_start_fresh().await {
                    Ok(_) => iptv_runtime::data::retry_startup(&owner),
                    Err(error) => handle_recovery_store_error(ui_owner, &owner, error),
                }
            });
        }
        Effect::RestoreBackup => {
            crate::wiring::tasks::spawn_in_app(async move {
                let owner = crate::wiring::runtime_owner::runtime();
                let root = owner.data_dir().to_owned();
                let label = crate::kit::i18n::tr("Patina backup");
                let file =
                    match crate::host::backup_documents::select_import(root.clone(), label).await {
                        Ok(Some(file)) => file,
                        Ok(None) => {
                            finish_work(ui_owner, None);
                            return;
                        }
                        Err(error) => {
                            let reason = iptv_runtime::backup::report("choosing a backup", error);
                            finish_work(ui_owner, Some(Notice::Message(reason)));
                            return;
                        }
                    };
                let path = file.path.clone();
                // The restore renames the data directory, which Windows refuses
                // while the desktop log inside it is open.
                let diagnostics = crate::host::diagnostics::suspend_storage();
                let restored = owner
                    .recover_corrupt_restore_backup(path, diagnostics)
                    .await;
                drop(file);
                match restored {
                    Ok(_) => {
                        crate::wiring::settings_wiring::refresh(ui_owner);
                        iptv_runtime::data::retry_startup(&owner);
                    }
                    Err(iptv_runtime::backup::RecoveryRestoreError::Store(error)) => {
                        handle_recovery_store_error(ui_owner, &owner, error);
                    }
                    Err(iptv_runtime::backup::RecoveryRestoreError::Backup(error)) => {
                        owner.start_recordings();
                        let reason =
                            iptv_runtime::backup::report("restoring backup in recovery", error);
                        let notice = match error.rejection() {
                            Some(rejection) => Notice::Rejection(rejection),
                            None => Notice::Message(reason),
                        };
                        finish_work(ui_owner, Some(notice));
                    }
                }
            });
        }
    }
}

pub(crate) fn store_failure_back(owner: Owner) -> bool {
    change_controls(owner, Recovery::back)
}

/// Recovery is a root screen once confirmations and details have been closed.
pub(crate) fn store_failure_back_leaves(owner: Owner) -> bool {
    controls(owner).is_some_and(Recovery::is_root)
}

pub(crate) fn store_failure_key(ui: nsh_core::prelude::Owner, action: iptv_nav::Action) {
    use iptv_nav::Action;
    let delta = match action {
        Action::MoveUp | Action::MoveLeft => -1,
        Action::MoveDown | Action::MoveRight => 1,
        Action::Select => {
            let effect = change_effect(ui, Recovery::select_focused);
            run_effect(ui, effect);
            return;
        }
        Action::Back => {
            let _ = store_failure_back(ui) || crate::shell::back::ask_before_leaving(ui);
            return;
        }
        _ => return,
    };
    if !change_controls(ui, |controls| controls.step(delta)) {
        let distance = crate::kit::scale::now() * 96.0;
        let scroll = crate::root::chrome::store_failure_scroll(ui);
        match action {
            Action::MoveUp => scroll.scroll_by(-distance),
            Action::MoveDown => scroll.scroll_by(distance),
            _ => {}
        }
    }
}

#[derive(Clone)]
pub(crate) struct RecoveryCallbacks {
    pub(crate) activate: Rc<dyn Fn(RecoveryAction)>,
    pub(crate) cancel_fresh: Rc<dyn Fn()>,
    pub(crate) confirm_fresh: Rc<dyn Fn()>,
    pub(crate) covered: Rc<dyn Fn() -> bool>,
}

pub(crate) fn store_failure_layer(
    chrome: ChromeStore,
    kit: Kit,
    touch: TouchHook,
    callbacks: RecoveryCallbacks,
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
            let cancel_cb = Rc::clone(&callbacks.cancel_fresh);
            let confirm_cb = Rc::clone(&callbacks.confirm_fresh);
            let activate_cb = Rc::clone(&callbacks.activate);
            let covered_cb = Rc::clone(&callbacks.covered);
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
                let on_cancel = Rc::clone(&cancel_cb);
                let on_confirm = Rc::clone(&confirm_cb);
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
                                        move || on_cancel(),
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
                                        move || on_confirm(),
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
            let content = view()
                .gap(move || size.px(14.0))
                .child(ui_kit::body(
                    size,
                    move || {
                        tr(match cause_kind() {
                            Some(RecoveryCause::NewerSchema) => {
                                "Install the same version you last used, or a newer one, then reopen Patina."
                            }
                            Some(RecoveryCause::Corrupt)
                                if has_action(RecoveryAction::RestoreBackup) =>
                            {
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
                            _ => {
                                "Open the details to see what prevented Patina from loading your library."
                            }
                        })
                    },
                ))
                .child(
                    when(move || confirming().is_some(), confirm_fresh_card).otherwise(move || {
                        action_buttons(
                            chrome,
                            (kit, touch),
                            size,
                            scrolling,
                            Rc::clone(&activate_cb),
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
            .accessibility_elements_hidden(move || covered_cb())
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn action_buttons(
    chrome: ChromeStore,
    (kit, touch): (Kit, TouchHook),
    scale: crate::kit::scale::Scale,
    scrolling: crate::kit::ui_kit::FocusScroll,
    on_activate: Rc<dyn Fn(RecoveryAction)>,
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
    let details_focused = move || focus_at(RecoveryAction::Details);
    let controls = move || {
        chrome
            .store_startup_failure()
            .map(|failure| failure.controls)
    };
    let restoring = move || controls().is_some_and(Recovery::restoring_backup);
    let starting_fresh = move || controls().is_some_and(Recovery::starting_fresh);
    let on_restore = Rc::clone(&on_activate);
    let on_fresh = Rc::clone(&on_activate);
    let on_retry = Rc::clone(&on_activate);
    let on_details = on_activate;

    view()
        .flex_row()
        .flex_wrap()
        .gap(move || scale.px(8.0))
        .child(when(
            move || has_action(RecoveryAction::RestoreBackup),
            move || {
                let on_restore = Rc::clone(&on_restore);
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
                        move || on_restore(RecoveryAction::RestoreBackup),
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
                let on_fresh = Rc::clone(&on_fresh);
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
                        move || on_fresh(RecoveryAction::StartFresh),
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
                let on_retry = Rc::clone(&on_retry);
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
                        move || on_retry(RecoveryAction::Retry),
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
                    move || on_details(RecoveryAction::Details),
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
