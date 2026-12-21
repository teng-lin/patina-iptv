use super::*;

#[test]
fn primary_first_hides_the_host_and_only_the_last_peer_requests_quit() {
    let mut lifecycle = Lifecycle::default();
    assert_eq!(lifecycle.peers_changed(true), None);

    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts {
            peers_open: true,
            ..Default::default()
        }),
        PrimaryClose::Hide
    );
    lifecycle.mark_hidden();
    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts {
            peers_open: true,
            ..Default::default()
        }),
        PrimaryClose::Ignore
    );
    assert_eq!(lifecycle.peers_changed(true), None);
    assert_eq!(
        lifecycle.peers_changed(false),
        Some(CloseIntent::LastHiddenWindow)
    );
    assert_eq!(lifecycle.peers_changed(false), None);

    let ticket = lifecycle
        .begin(CloseIntent::LastHiddenWindow, false)
        .unwrap();
    assert_eq!(
        lifecycle.complete(&ticket, false, false),
        Some(CloseIntent::LastHiddenWindow)
    );
    assert_eq!(lifecycle.complete(&ticket, false, false), None);
}

#[test]
fn peer_first_leaves_the_primary_in_charge_of_the_last_close() {
    let mut lifecycle = Lifecycle::default();
    assert_eq!(lifecycle.peers_changed(true), None);
    // The host stays logically open even when minimized or hidden by the OS.
    assert_eq!(lifecycle.peers_changed(false), None);
    assert!(!lifecycle.hidden());

    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts::default()),
        PrimaryClose::CheckRecorder
    );
    let ticket = lifecycle.begin(CloseIntent::LastMainWindow, false).unwrap();
    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts::default()),
        PrimaryClose::Ignore
    );
    assert!(
        lifecycle
            .begin(CloseIntent::LastMainWindow, false)
            .is_none()
    );
    assert_eq!(
        lifecycle.complete(&ticket, false, false),
        Some(CloseIntent::LastMainWindow)
    );
}

#[test]
fn reopening_retires_the_old_check_even_during_a_later_close_of_the_same_kind() {
    let mut lifecycle = Lifecycle::default();
    lifecycle.peers_changed(true);
    lifecycle.mark_hidden();
    let intent = lifecycle.peers_changed(false).unwrap();
    let old = lifecycle.begin(intent, false).unwrap();

    lifecycle.reopen();
    assert!(!lifecycle.hidden());
    assert_eq!(lifecycle.complete(&old, false, false), None);

    lifecycle.peers_changed(true);
    lifecycle.mark_hidden();
    let intent = lifecycle.peers_changed(false).unwrap();
    let fresh = lifecycle.begin(intent, false).unwrap();
    assert_eq!(lifecycle.complete(&old, false, false), None);
    assert_eq!(
        lifecycle.complete(&fresh, false, false),
        Some(CloseIntent::LastHiddenWindow)
    );
}

#[test]
fn explicit_reopen_cancels_the_primary_close_while_the_primary_is_still_visible() {
    let mut lifecycle = Lifecycle::default();
    let close = lifecycle.begin(CloseIntent::LastMainWindow, false).unwrap();
    assert!(!lifecycle.hidden());

    lifecycle.reopen();
    assert_eq!(lifecycle.complete(&close, false, false), None);
    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts::default()),
        PrimaryClose::CheckRecorder
    );
}

#[test]
fn a_new_peer_cancels_a_window_close_and_current_peers_are_checked_before_acceptance() {
    let mut lifecycle = Lifecycle::default();
    let old = lifecycle.begin(CloseIntent::LastMainWindow, false).unwrap();
    lifecycle.peers_changed(true);
    assert_eq!(lifecycle.peers_changed(false), None);
    assert_eq!(lifecycle.complete(&old, false, false), None);

    let reply_before_peer_observer = lifecycle.begin(CloseIntent::LastMainWindow, false).unwrap();
    assert_eq!(
        lifecycle.complete(&reply_before_peer_observer, false, true),
        None
    );
    assert_eq!(
        lifecycle.complete(&reply_before_peer_observer, false, false),
        None
    );
}

#[test]
fn quit_supersedes_the_window_close_and_survives_reopen_and_peer_creation() {
    let mut lifecycle = Lifecycle::default();
    let close = lifecycle.begin(CloseIntent::LastMainWindow, false).unwrap();
    let quit = lifecycle.begin(CloseIntent::Quit, false).unwrap();
    assert!(lifecycle.begin(CloseIntent::Quit, false).is_none());
    assert_eq!(lifecycle.complete(&close, false, false), None);

    lifecycle.reopen();
    lifecycle.peers_changed(true);
    assert_eq!(
        lifecycle.complete(&quit, false, true),
        Some(CloseIntent::Quit)
    );
    assert_eq!(lifecycle.complete(&quit, false, false), None);
}

#[test]
fn compact_close_returns_to_the_guide_and_system_close_bypasses_a_pending_check() {
    let mut lifecycle = Lifecycle::default();
    for peers_open in [false, true] {
        assert_eq!(
            lifecycle.primary_close(PrimaryCloseFacts {
                compact: true,
                peers_open,
                ..Default::default()
            }),
            PrimaryClose::ExitCompact
        );
    }
    let quit = lifecycle.begin(CloseIntent::Quit, false).unwrap();
    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts {
            system: true,
            compact: true,
            peers_open: true,
            ..Default::default()
        }),
        PrimaryClose::SystemShutdown
    );
    lifecycle.clear_pending();
    assert_eq!(lifecycle.complete(&quit, true, false), None);
    assert!(lifecycle.begin(CloseIntent::Quit, true).is_none());
    assert_eq!(
        lifecycle.primary_close(PrimaryCloseFacts {
            quitting: true,
            ..Default::default()
        }),
        PrimaryClose::Ignore
    );
}

#[test]
fn recording_policy_uses_the_original_intent_and_the_host_policy() {
    for intent in [CloseIntent::LastMainWindow, CloseIntent::LastHiddenWindow] {
        assert_eq!(intent.with_recording(true), RecordingClose::Hide);
        assert_eq!(intent.with_recording(false), RecordingClose::Confirm);
    }
    for keeps_recording in [false, true] {
        assert_eq!(
            CloseIntent::Quit.with_recording(keeps_recording),
            RecordingClose::ConfirmQuit
        );
    }
}
