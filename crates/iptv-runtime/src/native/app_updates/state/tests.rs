use super::super::github::ReleaseInfo;
use super::*;

fn release(version: &str) -> ReleaseCheck {
    ReleaseCheck {
        installed_version: "1.0.0".into(),
        release: ReleaseInfo {
            version: version.into(),
            notes: "Synthetic release notes".into(),
            published_at: None,
            url: "https://github.com/synthetic/patina/releases/tag/v2.0.0".into(),
            download: None,
        },
        status: ReleaseStatus::NoCompatiblePackage,
    }
}

fn complete(
    state: &mut Controller,
    now: i64,
    trigger: Trigger,
    frequency: Frequency,
    version: &str,
) {
    let token = state
        .begin_check(now, trigger, frequency)
        .expect("check due");
    assert!(state.finish_check(token, now, Ok(release(version))));
}

#[test]
fn weekly_schedule_checks_due_at_startup_resume_and_while_running() {
    assert_eq!(Frequency::default(), Frequency::OnLaunch);
    assert_eq!(Frequency::from_setting("unknown"), Frequency::OnLaunch);
    assert_eq!(Frequency::from_setting("weekly"), Frequency::Weekly);
    let mut state = Controller::default();
    complete(
        &mut state,
        1000,
        Trigger::Startup,
        Frequency::Weekly,
        "2.0.0",
    );
    assert!(
        state
            .begin_check(1000 + 7 * 86_400 - 1, Trigger::Automatic, Frequency::Weekly)
            .is_none()
    );
    assert!(
        state
            .begin_check(1000 + 7 * 86_400, Trigger::Automatic, Frequency::Weekly)
            .is_some()
    );
    // Polling and entering About cannot race the in-flight operation.
    assert!(
        state
            .begin_check(1000 + 8 * 86_400, Trigger::Manual, Frequency::Weekly)
            .is_none()
    );
}

#[test]
fn never_is_manual_only_and_on_launch_is_once_per_owner() {
    let mut state = Controller::default();
    for trigger in [Trigger::Startup, Trigger::Automatic] {
        assert!(state.begin_check(1, trigger, Frequency::Never).is_none());
    }
    complete(&mut state, 1, Trigger::Manual, Frequency::Never, "2.0.0");
    complete(
        &mut state,
        2,
        Trigger::Startup,
        Frequency::OnLaunch,
        "2.0.0",
    );
    assert!(
        state
            .begin_check(3, Trigger::Startup, Frequency::OnLaunch)
            .is_none()
    );
    assert!(
        state
            .begin_check(86_400, Trigger::Automatic, Frequency::OnLaunch)
            .is_none()
    );
    let mut restarted = Controller::default();
    restarted.restore(state.document()).unwrap();
    assert!(
        restarted
            .begin_check(4, Trigger::Startup, Frequency::OnLaunch)
            .is_some()
    );
}

#[test]
fn on_launch_waits_out_backoff_and_retries_failed_attempts_until_success() {
    let mut previous = Controller::default();
    let token = previous
        .begin_check(1000, Trigger::Startup, Frequency::OnLaunch)
        .unwrap();
    previous.finish_check(token, 1001, Err(CheckError::Network));
    let mut restarted = Controller::default();
    restarted.restore(previous.document()).unwrap();
    assert!(
        restarted
            .begin_check(1002, Trigger::Startup, Frequency::OnLaunch)
            .is_none()
    );
    assert!(
        restarted
            .begin_check(1030, Trigger::Automatic, Frequency::OnLaunch)
            .is_none()
    );
    let token = restarted
        .begin_check(1031, Trigger::Automatic, Frequency::OnLaunch)
        .unwrap();
    // A failed launch attempt uses bounded backoff (1h on the second failure)
    // and retries automatically once the backoff elapses.
    restarted.finish_check(token, 1032, Err(CheckError::Network));
    assert!(
        restarted
            .begin_check(1032 + 3600 - 1, Trigger::Automatic, Frequency::OnLaunch)
            .is_none()
    );
    let retry = restarted
        .begin_check(1032 + 3600, Trigger::Automatic, Frequency::OnLaunch)
        .unwrap();
    assert!(restarted.finish_check(retry, 1032 + 3601, Ok(release("2.0.0"))));
    assert_eq!(restarted.snapshot().notice, Some(release("2.0.0")));
    // Once a launch check succeeds, no further automatic checks run this session.
    assert!(
        restarted
            .begin_check(10_000, Trigger::Automatic, Frequency::OnLaunch)
            .is_none()
    );
    assert!(
        restarted
            .begin_check(10_001, Trigger::Startup, Frequency::OnLaunch)
            .is_none()
    );
}

#[test]
fn an_on_launch_rate_limit_keeps_the_normal_backoff() {
    let mut state = Controller::default();
    let token = state
        .begin_check(1000, Trigger::Startup, Frequency::OnLaunch)
        .unwrap();
    assert!(state.finish_check(token, 1001, Err(CheckError::RateLimited)));
    assert_eq!(state.snapshot().retry_after, Some(1901));
}

#[test]
fn queued_manual_intent_survives_restore_and_closed_panel_with_never_frequency() {
    let mut state = Controller::default();
    state.queue_manual_check();
    // Async restore may finish after the user closes the panel. It restores
    // durable preferences without replacing the live owner's explicit intent.
    state
        .restore(serde_json::json!({
            "version": 1, "last_attempt": 1000, "retry_after": 1900
        }))
        .unwrap();
    assert!(state.manual_check_pending());
    let token = state
        .begin_check(1001, Trigger::Startup, Frequency::Never)
        .unwrap();
    assert!(!state.manual_check_pending());
    state.queue_manual_check();
    assert!(
        state
            .begin_check(1002, Trigger::Automatic, Frequency::Never)
            .is_none()
    );
    assert!(!state.manual_check_pending());
    assert!(state.finish_check(token, 1003, Ok(release("2.0.0"))));
    assert_eq!(state.snapshot().notice, Some(release("2.0.0")));
    assert!(state.durable.notified_version.is_none());
    assert_eq!(state.document()["pending_version"], "2.0.0");
    assert!(
        state
            .begin_check(1004, Trigger::Automatic, Frequency::Never)
            .is_none()
    );
}

#[test]
fn directory_sync_failure_cannot_allow_an_older_save_to_replace_newer_state() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("schedule.json");
    let writes = Mutex::new(WrittenRevision::default());
    let newest = serde_json::json!({"version": 1, "pending_version": "3.0.0"});
    let old = serde_json::json!({"version": 1, "pending_version": "2.0.0"});
    let error = persist_document(&file, &newest, 2, &writes, |_| {
        Err(io::Error::other("synthetic directory sync failure"))
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "synthetic directory sync failure");
    {
        let written = writes.lock().unwrap();
        assert_eq!(written.visible, 2);
        assert!(!written.durable);
    }
    persist_document(&file, &old, 1, &writes, |_| {
        panic!("stale save must not sync")
    })
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap(),
        newest
    );
    // An equal-revision retry must still be allowed to finish the sync step.
    let mut synced = false;
    persist_document(&file, &newest, 2, &writes, |_| {
        synced = true;
        Ok(())
    })
    .unwrap();
    assert!(synced);
    assert!(writes.lock().unwrap().durable);
    persist_document(&file, &newest, 2, &writes, |_| {
        panic!("a successfully retried revision must not sync again")
    })
    .unwrap();
}

#[test]
fn successfully_synced_revision_does_not_repeat_the_save() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("schedule.json");
    let writes = Mutex::new(WrittenRevision::default());
    let acknowledged = serde_json::json!({"version": 1, "notified_version": "9.8.7"});
    persist_document(&file, &acknowledged, 3, &writes, |_| Ok(())).unwrap();
    // Discovery completion and notice acknowledgement can queue the same revision.
    persist_document(&file, &acknowledged, 3, &writes, |_| {
        panic!("an already durable revision must not sync again")
    })
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap(),
        acknowledged
    );
    let pending = serde_json::json!({"version": 1, "pending_version": "9.8.8"});
    persist_document(&file, &pending, 4, &writes, |_| Ok(())).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap(),
        pending
    );
}

#[test]
fn transient_windows_replace_errors_retry_and_succeed() {
    let mut attempts = 0usize;
    let mut waited = Vec::new();
    retry_transient_replace(
        "temp-file",
        |token| {
            attempts += 1;
            match attempts {
                1 => Err((io::Error::from_raw_os_error(5), token)),
                2 => Err((io::Error::from_raw_os_error(32), token)),
                _ => Ok(()),
            }
        },
        |delay| waited.push(delay),
    )
    .unwrap();
    assert_eq!(attempts, 3);
    assert_eq!(waited.len(), 2);
}

#[test]
fn non_transient_replace_errors_fail_immediately_and_retries_are_bounded() {
    let mut attempts = 0usize;
    let err = retry_transient_replace(
        "temp-file",
        |token| {
            attempts += 1;
            Err((io::Error::new(io::ErrorKind::NotFound, "missing"), token))
        },
        |_| panic!("non-transient errors must not sleep or retry"),
    )
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
    assert_eq!(attempts, 1);

    let mut transient_attempts = 0usize;
    let err = retry_transient_replace(
        "temp-file",
        |token| {
            transient_attempts += 1;
            Err((io::Error::from_raw_os_error(5), token))
        },
        |_| {},
    )
    .unwrap_err();
    assert_eq!(err.raw_os_error(), Some(5));
    assert_eq!(transient_attempts, REPLACE_RETRY_DELAYS_MS.len() + 1);
}

#[cfg(windows)]
#[test]
fn persist_temp_file_retries_while_a_reader_holds_destination_on_windows() {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 1;

    let temp_dir = tempfile::tempdir().unwrap();
    let file = temp_dir.path().join("schedule.json");
    std::fs::write(&file, br#"{"version":1,"skipped_version":null}"#).unwrap();

    let mut replacement = tempfile::NamedTempFile::new_in(temp_dir.path()).unwrap();
    let updated = br#"{"version":1,"skipped_version":"9.8.7"}"#;
    replacement.write_all(updated).unwrap();
    replacement.as_file().sync_all().unwrap();

    // Hold the destination without FILE_SHARE_DELETE so MoveFileExW fails with
    // ERROR_ACCESS_DENIED / ERROR_SHARING_VIOLATION on the first attempt, then
    // release it deterministically inside the retry callback.
    let mut held = Some(
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&file)
            .unwrap(),
    );
    let mut waits = 0usize;
    retry_transient_replace(
        replacement,
        |temp| {
            temp.persist(&file)
                .map(|_| ())
                .map_err(|e| (e.error, e.file))
        },
        |_| {
            waits += 1;
            held.take();
        },
    )
    .unwrap();
    assert_eq!(waits, 1);
    assert_eq!(std::fs::read(&file).unwrap(), updated);
}

#[test]
fn monthly_is_calendar_month_with_short_month_and_leap_year_clamping() {
    let time = |text: &str| DateTime::parse_from_rfc3339(text).unwrap().timestamp();
    for (last, due) in [
        ("2028-01-31T12:34:56Z", "2028-02-29T12:34:56Z"),
        ("2027-01-31T12:34:56Z", "2027-02-28T12:34:56Z"),
        ("2027-12-15T12:34:56Z", "2028-01-15T12:34:56Z"),
    ] {
        let mut state = Controller::default();
        complete(
            &mut state,
            time(last),
            Trigger::Startup,
            Frequency::Monthly,
            "2.0.0",
        );
        assert!(
            state
                .begin_check(time(due) - 1, Trigger::Automatic, Frequency::Monthly)
                .is_none()
        );
        assert!(
            state
                .begin_check(time(due), Trigger::Automatic, Frequency::Monthly)
                .is_some()
        );
    }
}

#[test]
fn failures_back_off_without_advancing_success_or_losing_cached_release() {
    let mut state = Controller::default();
    complete(&mut state, 1000, Trigger::Manual, Frequency::Daily, "2.0.0");
    let token = state
        .begin_check(1000 + 86_400, Trigger::Automatic, Frequency::Daily)
        .unwrap();
    state.finish_check(token, 1000 + 86_400, Err(CheckError::Network));
    let snapshot = state.snapshot();
    assert_eq!(snapshot.last_success, Some(1000));
    assert_eq!(snapshot.last_attempt, Some(1000 + 86_400));
    assert_eq!(snapshot.cached, Some(release("2.0.0")));
    assert_eq!(snapshot.error, Some(CheckError::Network));
    assert_eq!(snapshot.retry_after, Some(1000 + 86_400 + 900));
    let mut restarted = Controller::default();
    restarted.restore(state.document()).unwrap();
    assert!(
        restarted
            .begin_check(1000 + 86_400 + 899, Trigger::Startup, Frequency::Daily)
            .is_none()
    );
    let token = restarted
        .begin_check(1000 + 86_400 + 900, Trigger::Automatic, Frequency::Daily)
        .unwrap();
    restarted.finish_check(token, 1000 + 86_400 + 900, Err(CheckError::RateLimited));
    assert_eq!(
        restarted.snapshot().retry_after,
        Some(1000 + 86_400 + 900 + 3600)
    );
    // An explicit user request always retries, including during backoff.
    complete(
        &mut restarted,
        1000 + 86_400 + 901,
        Trigger::Manual,
        Frequency::Never,
        "2.0.0",
    );
    assert_eq!(restarted.snapshot().retry_after, None);
}

#[test]
fn skipped_and_seen_versions_survive_restart_but_manual_check_still_shows_them() {
    let mut state = Controller::default();
    complete(&mut state, 0, Trigger::Startup, Frequency::Daily, "2.0.0");
    assert_eq!(state.snapshot().notice, Some(release("2.0.0")));
    state.skip_version("2.0.0");
    let mut restarted = Controller::default();
    restarted.restore(state.document()).unwrap();
    complete(
        &mut restarted,
        86_400,
        Trigger::Startup,
        Frequency::Daily,
        "2.0.0",
    );
    assert!(restarted.snapshot().notice.is_none());
    complete(
        &mut restarted,
        86_401,
        Trigger::Manual,
        Frequency::Never,
        "2.0.0",
    );
    assert_eq!(restarted.snapshot().cached, Some(release("2.0.0")));
    complete(
        &mut restarted,
        2 * 86_400 + 1,
        Trigger::Automatic,
        Frequency::Daily,
        "3.0.0",
    );
    assert_eq!(restarted.snapshot().notice, Some(release("3.0.0")));
    restarted.acknowledge_notice();
    let mut again = Controller::default();
    again.restore(restarted.document()).unwrap();
    complete(
        &mut again,
        3 * 86_400 + 1,
        Trigger::Startup,
        Frequency::Daily,
        "3.0.0",
    );
    assert!(again.snapshot().notice.is_none());
}

#[test]
fn invalidate_cache_drops_inflight_check_clears_state_and_requeues_startup() {
    let mut state = Controller::default();
    let startup_token = state
        .begin_check(100, Trigger::Startup, Frequency::OnLaunch)
        .unwrap();
    state.invalidate_cache();
    // Stale completion from the previous channel is discarded.
    assert!(!state.finish_check(startup_token, 101, Ok(release("2.0.0"))));
    assert!(state.snapshot().cached.is_none());
    // Startup check was requeued for the new channel, while Frequency::Never is still honored.
    assert!(
        state
            .begin_check(102, Trigger::Automatic, Frequency::Never)
            .is_none()
    );
    let retried = state
        .begin_check(102, Trigger::Automatic, Frequency::OnLaunch)
        .unwrap();
    assert!(state.finish_check(retried, 103, Ok(release("2.0.0-beta.1"))));
    assert_eq!(state.snapshot().last_success, Some(103));
    assert!(state.snapshot().cached.is_some());

    // A later channel switch clears cached release, notice, and last_success.
    state.invalidate_cache();
    let snap = state.snapshot();
    assert!(snap.cached.is_none());
    assert!(snap.notice.is_none());
    assert!(snap.last_success.is_none());

    // Switching channels during an in-flight manual check requeues manual intent.
    let manual = state
        .begin_check(104, Trigger::Manual, Frequency::Never)
        .unwrap();
    assert!(!state.manual_check_pending());
    state.invalidate_cache();
    assert!(!state.finish_check(manual, 105, Ok(release("2.0.0"))));
    assert!(state.manual_check_pending());
}

#[test]
fn stale_completions_cannot_clear_or_replace_current_check() {
    let mut state = Controller::default();
    let first = state
        .begin_check(0, Trigger::Manual, Frequency::Never)
        .unwrap();
    assert!(state.finish_check(first, 1, Ok(release("2.0.0"))));
    let second = state
        .begin_check(2, Trigger::Manual, Frequency::Never)
        .unwrap();
    assert!(!state.finish_check(first, 3, Ok(release("9.0.0"))));
    assert!(state.snapshot().checking);
    assert_eq!(state.snapshot().cached, Some(release("2.0.0")));
    assert!(state.finish_check(second, 4, Ok(release("3.0.0"))));
}

#[test]
fn opening_updates_joins_scheduled_work_but_only_display_acknowledges_the_result() {
    let mut state = Controller::default();
    let token = state
        .begin_check(0, Trigger::Startup, Frequency::Weekly)
        .unwrap();
    assert!(
        state
            .begin_check(1, Trigger::Manual, Frequency::Weekly)
            .is_none()
    );
    assert!(state.snapshot().checking);
    assert!(state.finish_check(token, 2, Ok(release("2.0.0"))));
    assert_eq!(state.snapshot().cached, Some(release("2.0.0")));
    // The user may have closed the panel while the joined request was pending.
    assert_eq!(state.snapshot().notice, Some(release("2.0.0")));
    assert!(state.durable.notified_version.is_none());
    let mut restarted = Controller::default();
    restarted.restore(state.document()).unwrap();
    complete(
        &mut restarted,
        3,
        Trigger::Startup,
        Frequency::Weekly,
        "2.0.0",
    );
    assert!(restarted.snapshot().notice.is_some());
    restarted.acknowledge_notice();
    assert!(restarted.snapshot().notice.is_none());
    assert_eq!(restarted.durable.notified_version.as_deref(), Some("2.0.0"));
}

#[test]
fn pending_notice_refresh_is_not_a_repeating_check_and_clear_actions_are_durable() {
    for frequency in [Frequency::Weekly, Frequency::Monthly] {
        let mut state = Controller::default();
        complete(&mut state, 1000, Trigger::Startup, frequency, "2.0.0");
        assert_eq!(state.document()["pending_version"], "2.0.0");
        // A notice deferred by full-screen viewing is already held by this owner.
        assert!(
            state
                .begin_check(1001, Trigger::Automatic, frequency)
                .is_none()
        );
        for action in ["acknowledge", "skip", "manual", "current"] {
            let mut restarted = Controller::default();
            restarted.restore(state.document()).unwrap();
            complete(&mut restarted, 1002, Trigger::Startup, frequency, "2.0.0");
            assert!(restarted.snapshot().notice.is_some());
            match action {
                "acknowledge" => restarted.acknowledge_notice(),
                "skip" => restarted.skip_version("2.0.0"),
                "manual" => {
                    complete(&mut restarted, 1003, Trigger::Manual, frequency, "2.0.0");
                    // Fetching alone is not evidence that the panel stayed open.
                    assert!(restarted.snapshot().notice.is_some());
                    restarted.acknowledge_notice();
                }
                _ => {
                    let token = restarted
                        .begin_check(1003, Trigger::Manual, frequency)
                        .unwrap();
                    let mut current = release("2.0.0");
                    current.status = ReleaseStatus::Current;
                    restarted.finish_check(token, 1003, Ok(current));
                }
            }
            assert!(
                restarted.document()["pending_version"].is_null(),
                "{action}"
            );
            let mut again = Controller::default();
            again.restore(restarted.document()).unwrap();
            assert!(
                again
                    .begin_check(1004, Trigger::Startup, frequency)
                    .is_none(),
                "{action}"
            );
        }
    }
}

#[tokio::test]
async fn unseen_release_is_refreshed_after_disk_restart_before_normal_due_time() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("profile");
    let make = || {
        crate::Runtime::new(crate::Ports::new(directory.clone(), |_| {
            Err(crate::model::StoreError::unavailable(
                "synthetic unavailable key",
            ))
        }))
    };
    {
        let owner = make();
        owner.start_services();
        owner.restore_app_update_state().await.unwrap();
        let token = owner
            .begin_app_update_check(1000, Trigger::Startup, Frequency::Monthly)
            .unwrap();
        owner.finish_app_update_check(token, 1001, Ok(release("2.0.0")));
        // Full-screen playback prevents this notice being shown before exit.
        assert!(owner.app_update_snapshot().notice.is_some());
        owner.persist_app_update_state().await.unwrap();
    }
    {
        let owner = make();
        owner.start_services();
        owner.restore_app_update_state().await.unwrap();
        assert!(owner.app_update_snapshot().cached.is_none());
        assert!(
            owner
                .begin_app_update_check(1002, Trigger::Startup, Frequency::Never)
                .is_none()
        );
        let token = owner
            .begin_app_update_check(1002, Trigger::Startup, Frequency::Monthly)
            .unwrap();
        owner.finish_app_update_check(token, 1003, Err(CheckError::Network));
        owner.persist_app_update_state().await.unwrap();
    }
    {
        let owner = make();
        owner.start_services();
        owner.restore_app_update_state().await.unwrap();
        assert!(
            owner
                .begin_app_update_check(1902, Trigger::Startup, Frequency::Monthly)
                .is_none()
        );
        let token = owner
            .begin_app_update_check(1903, Trigger::Automatic, Frequency::Monthly)
            .unwrap();
        owner.finish_app_update_check(token, 1904, Ok(release("2.0.0")));
        assert_eq!(owner.app_update_snapshot().notice, Some(release("2.0.0")));
        assert!(
            owner
                .begin_app_update_check(1905, Trigger::Automatic, Frequency::Monthly)
                .is_none()
        );
        owner.acknowledge_app_update_notice();
        owner.persist_app_update_state().await.unwrap();
    }
    let owner = make();
    owner.start_services();
    owner.restore_app_update_state().await.unwrap();
    assert!(
        owner
            .begin_app_update_check(2000, Trigger::Startup, Frequency::Monthly)
            .is_none()
    );
}

#[test]
fn current_or_ahead_results_clear_obsolete_notice_and_clock_rollback_remains_usable() {
    let mut state = Controller::default();
    complete(
        &mut state,
        1000,
        Trigger::Startup,
        Frequency::Weekly,
        "2.0.0",
    );
    let token = state
        .begin_check(900, Trigger::Automatic, Frequency::Weekly)
        .unwrap();
    let mut current = release("2.0.0");
    current.status = ReleaseStatus::Current;
    state.finish_check(token, 900, Ok(current));
    assert!(state.snapshot().notice.is_none());
    assert!(
        state
            .begin_check(901, Trigger::Automatic, Frequency::Weekly)
            .is_none()
    );

    // Failure backoff also uses the corrected clock, rather than suppressing
    // discovery until the wall clock catches up to a previous incorrect date.
    let token = state
        .begin_check(1000, Trigger::Manual, Frequency::Never)
        .unwrap();
    state.finish_check(token, 1000, Err(CheckError::Network));
    assert!(
        state
            .begin_check(800, Trigger::Automatic, Frequency::Weekly)
            .is_some()
    );
}

#[tokio::test]
async fn actual_runtime_persists_schedule_beside_profile_and_reloads_on_restart() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("profile");
    let make = || {
        crate::Runtime::new(crate::Ports::new(directory.clone(), |_| {
            Err(crate::model::StoreError::unavailable(
                "synthetic unavailable key",
            ))
        }))
    };
    {
        let owner = make();
        owner.start_services();
        owner.restore_app_update_state().await.unwrap();
        let token = owner
            .begin_app_update_check(1000, Trigger::Startup, Frequency::Weekly)
            .unwrap();
        owner.finish_app_update_check(token, 1001, Ok(release("2.0.0")));
        owner.skip_app_update_version("2.0.0");
        owner.persist_app_update_state().await.unwrap();
    }
    // A restored/replaced library must not reset the automatic discovery timer.
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    let owner = make();
    owner.start_services();
    owner.restore_app_update_state().await.unwrap();
    assert_eq!(owner.app_update_snapshot().last_success, Some(1001));
    assert_eq!(
        owner.app_update_snapshot().skipped_version.as_deref(),
        Some("2.0.0")
    );
    assert!(
        owner
            .begin_app_update_check(1002, Trigger::Startup, Frequency::Weekly)
            .is_none()
    );
    let token = owner
        .begin_app_update_check(1003, Trigger::Manual, Frequency::Never)
        .unwrap();
    owner.finish_app_update_check(token, 1004, Ok(release("2.0.0")));
    assert_eq!(owner.app_update_snapshot().cached, Some(release("2.0.0")));
}

#[tokio::test]
async fn corrupt_schedule_reports_failure_and_leaves_manual_discovery_available() {
    let owner = crate::Runtime::default();
    owner.start_services();
    let file = path(owner.data_dir());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"not JSON").unwrap();
    assert!(owner.restore_app_update_state().await.is_err());
    assert!(
        owner
            .begin_app_update_check(1, Trigger::Manual, Frequency::Never)
            .is_some()
    );
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}
