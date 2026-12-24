"""Check async ownership models, Rust examples and deliberate policy regressions."""

import argparse
from pathlib import Path
import re

import antt_contracts

ROOT = Path(__file__).resolve().parents[2]
PROJECT = Path("contracts/ownership")
CLAIMS = {
    "Playback": (
        "mv_skipping_recheck_double_commits",
        "mv_competing_requests_at_most_one_commits",
        "mv_canceled_cannot_add",
        "mv_replaced_session_cannot_add",
        "mv_replaced_target_cannot_add",
        "mv_failed_prep_cannot_add",
        "mv_add_safe",
        "reauthorize_equiv_shared",
        "retry_surface_equiv_shared",
        "secondary_window_report_scope_differs",
        "reauthorize_refusal_stops_without_reopen",
        "reauthorize_displaced_reports_before_opener",
        "retry_https_save_failure_aborts_before_mint",
        "naive_stale_publish_hijacks_retune",
        "tokenless_delayed_event_corrupts_retuned_session",
        "strict_retune_and_retry_positive",
        "strict_stop_fences_late_events",
        "strict_stale_publish_is_noop",
        "strict_stale_token_is_noop",
        "strict_playback_safe",
    ),
    "SoundHandoff": (
        "naive_unverified_prior_hands_sound_to_removed_tile",
        "naive_surface_only_close_steals_replacement_sound",
        "prior_live_tile_regains_sound_on_close",
        "removed_prior_tile_skipped_to_fallback",
        "muted_fallback_stays_silent_when_prior_gone",
        "muted_prior_stays_scrubbed_on_repeated_window",
        "muted_prior_skips_to_unmuted_fallback",
        "stale_close_on_reused_surface_preserves_replacement",
        "stopped_window_cannot_take_sound",
        "stale_window_id_preserves_surface_occupant",
        "sound_handoff_safe",
    ),
    "Recording": (
        "naive_delete_races_inflight_prepare",
        "multi_surface_release_and_delete_progress",
        "startCapturing_inv",
        "startCompleted_inv",
        "stepSafe_preserves_inv",
        "runSafe_preserves_inv",
        "safe_trace_invariant",
        "stale_close_blocks_activation",
        "delete_succeeds_after_legitimate_release",
        "naive_detached_close_breaks_successor_leases",
        "detached_close_preserves_successor_active_and_pending_progress",
        "detached_caller_is_noop",
        "stepOwned_preserves_inv",
        "runOwned_preserves_inv",
        "canDeleteSafe_implies_idle",
    ),
    "Publication": (
        "naive_unkeyed_late_publish_corrupts_retry",
        "retry_after_cancel_and_failure_progresses",
        "wait_for_commit_cancel_delivers_terminal_and_retires",
        "stale_id_publish_is_noop",
        "retired_publish_is_noop",
        "stale_epoch_publish_is_noop",
        "stale_cancel_is_noop",
        "supersede_fences_older_publish",
        "terminal_publish_retires_slot",
        "startState_inv",
        "stepFixed_preserves_inv",
        "publication_safe",
        "naive_replacement_strands_window_a",
        "busy_reject_preserves_active_and_admits_fresh_id",
        "busy_rejected_then_retry_after_retire_succeeds",
        "busy_stale_publish_is_noop",
        "stepBusy_preserves_inv",
        "busy_admission_safe",
    ),
    "Persistence": (
        "naive_stale_save_regresses_disk",
        "superseded_save_preserves_newer_disk_positive",
        "older_save_after_newer_fail_reconciles_live",
        "failed_write_rolls_back_to_disk",
        "stale_save_is_noop",
        "stale_failure_preserves_current",
        "persistence_safe",
    ),
    "Catalog": (
        "naive_id_and_op_only_corrupts_recreated_source",
        "stale_rejected_and_fresh_refresh_commits_progress",
        "startSeeded_inv",
        "stepSafe_preserves_inv",
        "runSafe_preserves_inv",
        "safe_trace_invariant",
        "recreated_source_rejects_stale_commit",
        "edited_source_rejects_stale_failure",
    ),
    "RootStore": (
        "single_lookup_equiv_repeated",
        "absent_and_installing_reads_false",
        "stale_retained_snapshot_counterexample",
        "reresolve_avoids_stale_snapshot",
        "ambient_lookup_leaks_parent_during_install",
        "child_install_and_replace_positive",
        "installing_hides_parent_store",
        "foreign_owner_tag_rejected",
        "parent_events_preserve_child_lookup",
        "root_store_safe",
    ),
    "CastControls": (
        "handoff_can_queue_and_return_local_pause",
        "newer_toggle_returns_to_router_once",
        "naive_stale_reply_corrupts_new_session",
        "handoff_pause_and_reply_positive",
        "ineligible_remote_pause_is_noop",
        "stale_reply_is_noop",
        "busy_pause_never_mutates_local",
        "cast_controls_safe",
        "disposition_preserves_legacy_routing",
        "busy_non_remote_holds_and_returns_local",
        "disconnected_reply_is_noop",
    ),
    "SportsReservation": (
        "surface_only_stale_release_clobbers_successor",
        "stage_inherit_stale_inert_and_current_restores_once",
        "stale_revision_release_is_noop",
        "supersede_inherits_parked_and_advances_rev",
        "reservation_owner_safe",
    ),
    "SportsAnswers": (
        "ambient_runtime_misroutes_across_roots",
        "scoped_two_root_linked_unconfirm_and_expiry_positive",
        "scoped_ignores_ambient_switch",
        "scoped_roots_isolated_confirm",
        "scoped_roots_isolated_unconfirm",
        "scoped_confirm_alias_links_canon",
        "scoped_unconfirm_clears_linked_preserves_other",
        "scoped_expiry_lapses_keys",
        "scoped_answers_safe",
    ),
    "ChromeFacts": (
        "unsafe_take_some_shortcut_breaks_unmatched_and_inactive",
        "channel_number_take_active_equiv",
        "channel_number_active_vs_inactive_effects",
        "select_with_shared_and_fallback_equiv",
        "back_vs_select_inactive_update_diff",
        "naive_keys_shown_diverges_when_absent",
        "fallback_defaults_when_absent",
        "live_preserves_input_facts",
        "narrow_equiv_current",
        "tracked_vs_untracked_limits",
        "unguarded_return_to_browse_clobbers_overlay",
        "return_to_browse_equiv",
        "return_to_browse_guards_non_fullscreen",
        "conditional_edit_vs_replacement_on_empty",
        "failure_edit_equiv_current",
        "failure_replace_equiv_current",
        "failure_notice_policy",
    ),
    "SettingsEditorVpn": (
        "naive_stale_edit_applies_during_native_dialog",
        "naive_stale_vpn_reply_corrupts_reopened_surface",
        "editor_native_handoff_reopen_and_vpn_positive",
        "pending_phone_handoff_fenced_by_page_or_editor_replace",
        "stale_edit_cmd_is_noop",
        "stale_vpn_reply_is_noop",
        "stale_close_preserves_reopened_surface",
        "settings_editor_vpn_safe",
    ),
}
MUTATIONS = (
    (
        "Playback",
        "  cond free (cond req.active (cond req.canceled false (cond req.prepOk (cond (eqb req.reqSession curSess) req.targetCurrent false) false)) false) false",
        "  cond true (cond req.active (cond req.canceled false (cond req.prepOk (cond (eqb req.reqSession curSess) req.targetCurrent false) false)) false) false",
        "mv_competing_requests_at_most_one_commits",
    ),
    (
        "RootStore",
        "  cond (eqb (lookupLocalChild st) 0) wsNone (wsReady (lookupLocalChild st))",
        "  wsReady (lookupLocalChild st)",
        "absent_and_installing_reads_false",
    ),
    (
        "ChromeFacts",
        "| cbActive tgt ↦ record { lookup = cnReady (record s { buf = cbInactive; updates = suc s.updates }); consumed = true; target = tgt }",
        "| cbActive tgt ↦ record { lookup = cnReady (record s { buf = cbInactive; updates = suc s.updates }); consumed = isTargetSome tgt; target = tgt }",
        "channel_number_take_active_equiv",
    ),
    (
        "Playback",
        "            (let reportMain = i.isSurfaceZero in roOpen reportMain i.isSurfaceZero false)",
        "            (let reportMain = i.primary in roOpen reportMain i.isSurfaceZero false)",
        "reauthorize_equiv_shared",
    ),
    (
        "CastControls",
        "classifyPause false true false = pdHeldAndLocal",
        "classifyPause false true false = pdHeld",
        "disposition_preserves_legacy_routing",
    ),
    (
        "CastControls",
        "    (cond st.remote -- live remote required for control reply",
        "    (cond true -- live remote required for control reply",
        "disconnected_reply_is_noop",
    ),
    (
        "ChromeFacts",
        "cond (isFullscreen s.vm) (clReady (applyLive (ccSetMode bdef) s)) (clReady s)",
        "clReady (applyLive (ccSetMode bdef) s)",
        "return_to_browse_equiv",
    ),
    (
        "ChromeFacts",
        "shouldClearNotice hasEffect confirmingFresh = cond hasEffect true confirmingFresh",
        "shouldClearNotice hasEffect confirmingFresh = hasEffect",
        "failure_notice_policy",
    ),
    ("CastControls", "(cond (eqb t st.pendingTicket)", "(cond true", "newer_toggle_returns_to_router_once"),
    ("CastControls", "      (cond (eqb st.pendingTicket t)", "      (cond true", "stale_reply_is_noop"),
    (
        "CastControls",
        "(cond (supportsCmd st p)\n        (record st {",
        "(cond true\n        (record st {",
        "ineligible_remote_pause_is_noop",
    ),
    (
        "SportsReservation",
        "    (cond (eqb st.activeRev r)\n      (cond (eqb st.parkedSession 0)",
        "    (cond true\n      (cond (eqb st.parkedSession 0)",
        "stale_revision_release_is_noop",
    ),
    (
        "SportsReservation",
        "    (record st {\n      activeRev = st.nextRev;",
        "    (record st {\n      parkedSession = 0;\n      activeRev = st.nextRev;",
        "supersede_inherits_parked_and_advances_rev",
    ),
    ("SportsAnswers", "targetScoped r _ = r", "targetScoped r st = st.ambientRt", "scoped_roots_isolated_confirm"),
    (
        "SportsAnswers",
        "storeUnconfirm kCanon s = record s { canon = emptySlot; alias = emptySlot }",
        "storeUnconfirm kCanon s = record s { canon = emptySlot }",
        "scoped_unconfirm_clears_linked_preserves_other",
    ),
    (
        "ChromeFacts",
        "narrowKeysShown lk = cond (isReady lk) (keyHints (narrowInput lk)) false",
        "narrowKeysShown lk = keyHints (narrowInput lk)",
        "narrow_equiv_current",
    ),
    ("ChromeFacts", "narrowMode clInstalling = vmGuide", "narrowMode clInstalling = vmOverlay", "narrow_equiv_current"),
    (
        "SoundHandoff",
        "(cond (cond scrubbed.hasBefore (isEligible scrubbed scrubbed.beforeOwner) false)",
        "(cond scrubbed.hasBefore",
        "removed_prior_tile_skipped_to_fallback",
    ),
    (
        "SoundHandoff",
        "    hasBefore = cond (playerEq marked.beforeOwner p) false marked.hasBefore;",
        "    hasBefore = marked.hasBefore;",
        "muted_prior_stays_scrubbed_on_repeated_window",
    ),
    (
        "SoundHandoff",
        "cond (cond st.surf1Open (eqb st.surf1Id wid) false)\n      (record st { surf1Playing = false })",
        "cond st.surf1Open\n      (record st { surf1Playing = false })",
        "stale_window_id_preserves_surface_occupant",
    ),
    ("Playback", "(cond (eqb st.session s)", "(cond true", "strict_stale_publish_is_noop"),
    ("Playback", "(cond (eqb st.pubToken tok)", "(cond true", "strict_stale_token_is_noop"),
    (
        "Recording",
        "(andb (notb st.s1Active) (prepEmpty st.prepOwner))))",
        "(andb (notb st.s1Active) true)))",
        "canDeleteSafe_implies_idle",
    ),
    ("Recording", "(cond (andb (eqb st.s0Gen t) st.exists)", "(cond st.exists", "stale_close_blocks_activation"),
    (
        "Recording",
        "  | detached \u21a6 st",
        "  | detached \u21a6 stepSafe oe.event st",
        "detached_caller_is_noop",
    ),
    ("Publication", "cond st.active (eqb st.activeId oid) false", "st.active", "stale_id_publish_is_noop"),
    (
        "Publication",
        "cond (eqb st.storeEpoch ep) (eqb st.activeEpoch ep) false",
        "true",
        "stale_epoch_publish_is_noop",
    ),
    ("Publication", "(busyOccupied st)", "false", "busy_reject_preserves_active_and_admits_fresh_id"),
    ("Persistence", "cond (ltb ver st.published) st", "cond false st", "stale_save_is_noop"),
    (
        "Persistence",
        "cond (eqb st.revision ver)\n    (record st { pending = false; current = st.saved })",
        "cond true\n    (record st { pending = false; current = st.saved })",
        "stale_failure_preserves_current",
    ),
    (
        "Catalog",
        "canCommitSafe st = andb st.slotAlive (eqb st.slotInc st.jobInc)",
        "canCommitSafe st = st.slotAlive",
        "recreated_source_rejects_stale_commit",
    ),
    (
        "Catalog",
        "canFailSafe st = andb (eqb st.slotInc st.jobInc) st.slotAlive",
        "canFailSafe st = st.slotAlive",
        "edited_source_rejects_stale_failure",
    ),
    ("RootStore", "cond (eqb reqOwner instOwner) sid 0", "cond true sid 0", "foreign_owner_tag_rejected"),
    (
        "RootStore",
        "lookupLocalChild st = resolveOwned st.childLive 2 st.childSlot",
        "lookupLocalChild st = cond (eqb (resolveOwned st.childLive 2 st.childSlot) 0) (lookupLocalParent st) (resolveOwned st.childLive 2 st.childSlot)",
        "installing_hides_parent_store",
    ),
    (
        "SettingsEditorVpn",
        "      (cond (eqb st.version v)",
        "      (cond true",
        "stale_edit_cmd_is_noop",
    ),
    (
        "SettingsEditorVpn",
        "  cond st.isOpen (cond st.nativeDialog false true) false",
        "  st.isOpen",
        "stale_edit_cmd_is_noop",
    ),
    (
        "SettingsEditorVpn",
        "      (cond (eqb st.sessionEpoch sess)",
        "      (cond true",
        "stale_vpn_reply_is_noop",
    ),
)

# This is an inventory of executable examples. Rust CI runs the tests.
COMPANIONS = {
    "SettingsEditorVpn": [
        (
            "iptv-app/src/stores/settings_screen/vpn.rs",
            "stale_phone_handoff_and_blocked_switch_do_not_hijack_other_tabs_or_duplicate_starts",
        ),
        (
            "iptv-app/src/shell/mixed/session.rs",
            "surface_reuse_fences_stale_mount_stale_version_and_late_cleanup",
        ),
        (
            "iptv-app/src/stores/settings_screen.rs",
            "stale_settings_command_after_close_and_reopen_does_not_run",
        ),
        (
            "iptv-app/src/stores/settings_screen.rs",
            "phone_handoff_survives_remote_focus_moves",
        ),
        (
            "iptv-app/src/stores/settings_screen/vpn.rs",
            "enter_link_and_custom_dns_flows_cover_validation_submit_and_cancel",
        ),
        (
            "iptv-app/src/stores/settings_screen/vpn.rs",
            "server_picker_import_cached_and_dns_picker_dpad_navigation",
        ),
    ],
    "ChromeFacts": [
        (
            "iptv-app/src/root/panels.rs",
            "take_channel_number_distinguishes_modes_absence_and_disposal",
        ),
        (
            "iptv-app/src/shell/startup_view.rs",
            "recovery_edits_preserve_effects_notices_and_the_current_failure",
        ),
        (
            "iptv-app/src/shell/startup_view.rs",
            "recovery_edits_skip_absent_windows_and_do_not_subscribe_or_republish_noops",
        ),
        (
            "iptv-app/src/root/chrome.rs",
            "return_to_browse_from_fullscreen_transitions_only_fullscreen_without_subscribing",
        ),
        (
            "iptv-app/src/root/chrome.rs",
            "return_to_browse_from_fullscreen_handles_missing_and_disposed_owners",
        ),
        (
            "iptv-app/src/stores/fakes/window_tests.rs",
            "w_chrome_defaults_do_not_grant_key_hints_or_commands_to_a_missing_window",
        ),
    ],
    "SportsReservation": [
        ("iptv-presentation/src/playback/tune.rs", "a_release_answer_for_another_reservation_restores_nothing"),
        ("iptv-presentation/src/playback/tune.rs", "a_choice_over_a_reservation_already_released_still_takes_its_ticket"),
        ("iptv-app/src/root/sports_watch.rs", "row45_abandon_unstarted_resumes_parked_session_for_unpublished_verified_choice"),
    ],
    "SportsAnswers": [
        (
            "iptv-app/src/root/sports_watch.rs",
            "two_roots_bind_confirmations_reads_and_deferred_undo_to_accepting_runtime",
        ),
        ("iptv-app/src/root/sports_watch.rs", "a_viewers_answer_follows_a_merged_game_across_its_listings"),
        (
            "iptv-runtime/src/sports.rs",
            "sports_confirmations_isolate_independent_runtime_owners_and_enforce_expiry_and_revocation",
        ),
    ],
    "CastControls": [
        (
            "iptv-app/src/stores/cast.rs",
            "connecting_cast_holds_pause_without_taking_it_from_the_local_player",
        ),
        (
            "iptv-app/src/stores/cast.rs",
            "play_pause_capability_gates_dispatch_and_busy_toggles_hold_intent",
        ),
        (
            "iptv-app/src/stores/cast.rs",
            "play_here_queued_during_in_flight_pause_hands_back_after_pause_completes",
        ),
        (
            "iptv-app/src/stores/cast.rs",
            "late_pause_completion_after_disconnect_or_superseded_control_is_ignored",
        ),
    ],
    "Playback": [
        ("iptv-presentation/src/multiview.rs", "competing_adds_respect_picker_and_last_surface"),
        ("iptv-presentation/src/multiview.rs", "stale_surface_and_failed_add_do_not_mutate"),
        (
            "iptv-app/src/root/sports_tune.rs",
            "a_sports_commit_for_a_reservation_that_was_replaced_is_refused",
        ),
        (
            "iptv-app/src/root/multiview.rs",
            "sports_multiview_commits_without_picker_or_existing_tile_changes",
        ),
        (
            "iptv-app/src/playback/player/tests.rs",
            "continue_surface_reopen_respects_opener_refusal_aborts_and_report_scope",
        ),
        (
            "iptv-app/src/playback/player/tune_reports_tests.rs",
            "reauthorizing_the_main_surface_reports_the_move_to_its_new_session",
        ),
        (
            "iptv-app/src/playback/player/tune_reports_tests.rs",
            "a_displaced_main_transport_reports_only_when_a_choice_waits",
        ),
        ("iptv-player-mpv/src/mpv/mod.rs", "position_carries_originating_token_and_drops_stale_tokens"),
        ("iptv-player-mpv/src/mpv/mod.rs", "stop_idle_carries_retiring_source_token"),
        ("iptv-app/src/playback/player.rs", "delayed_position_cannot_advance_a_replacement_stream"),
        (
            "iptv-app/src/playback/player/tests.rs",
            "a_reused_player_surface_accepts_only_the_new_windows_archive_events",
        ),
        ("iptv-core/src/playback.rs", "callbacks_belong_to_published_session_and_token"),
    ],
    "SoundHandoff": [
        ("iptv-app/src/stores/player_windows.rs", "a_closed_window_hands_its_sound_to_the_tile_it_came_from"),
        ("iptv-app/src/stores/player_windows.rs", "a_stopped_window_gives_up_its_sound_and_cannot_take_one"),
    ],
    "Recording": [
        (
            "iptv-runtime/src/recordings/tests.rs",
            "a_drained_ui_cannot_close_or_invalidate_its_successors_recording_playback_lease",
        ),
        (
            "iptv-runtime/src/recordings/tests.rs",
            "concurrent_surfaces_keep_independent_recording_relays_progress_and_delete_guards",
        ),
        (
            "iptv-runtime/src/recordings/tests.rs",
            "closing_a_surface_while_preparing_rejects_stale_completion_and_preserves_other_surfaces",
        ),
    ],
    "Publication": [
        (
            "iptv-app/src/stores/wizard.rs",
            "disposing_owner_cancels_active_import_without_affecting_completed_or_later_attempts",
        ),
        (
            "iptv-runtime/src/data.rs",
            "wizard_import_rejects_simultaneous_owner_with_busy_and_preserves_cancel_retry",
        ),
        ("iptv-presentation/src/wizard.rs", "cancel_stops_the_import_and_returns_to_submit_with_values_kept"),
        ("iptv-presentation/src/wizard.rs", "cancel_with_a_typed_guide_waits_for_the_matching_commit_result"),
    ],
    "Persistence": [
        ("iptv-runtime/src/settings.rs", "failed_write_keeps_the_previous_settings_after_restart"),
        (
            "iptv-runtime/src/settings.rs",
            "a_superseded_playlist_save_reports_failure_and_preserves_the_newer_sports_choice",
        ),
    ],
    "Catalog": [
        (
            "iptv-runtime/src/imports/recovery_tests.rs",
            "cached_guide_refresh_cannot_overwrite_a_recreated_sources_guide_and_fresh_still_commits",
        ),
        (
            "iptv-runtime/src/imports/recovery_tests.rs",
            "cached_guide_failure_cannot_record_an_error_on_an_edited_source",
        ),
        (
            "iptv-runtime/src/imports/recovery_tests.rs",
            "cached_guide_discard_cannot_delete_a_recreated_sources_guide",
        ),
        (
            "iptv-runtime/src/imports/recovery_tests.rs",
            "an_old_staged_completion_cannot_replace_a_recreated_source_with_the_same_config",
        ),
        (
            "iptv-runtime/src/imports/recovery_tests.rs",
            "a_configuration_edit_fences_an_old_stage_without_reusing_the_source_id",
        ),
    ],
    "RootStore": [
        (
            "iptv-app/src/shell/back.rs",
            "back_controls_tracks_description_and_handles_missing_and_disposed_owners",
        ),
        (
            "iptv-app/src/stores/fakes/window_tests.rs",
            "w_typed_main_stores_are_hidden_during_secondary_construction",
        ),
    ],
}


def require_test(module, source, text, name):
    pattern = rf"^\s*#\[(?:tokio::)?test\]\s+(?:async )?fn {re.escape(name)}\("
    if not re.search(pattern, text, re.M):
        raise ValueError(f"missing Rust test for {module} in {source}: {name}")


def inventory(root):
    antt_contracts.inventory(root / PROJECT, CLAIMS)
    if COMPANIONS.keys() != CLAIMS.keys():
        raise ValueError("every model needs Rust examples")
    for module, examples in COMPANIONS.items():
        if not examples:
            raise ValueError(f"no Rust examples for {module}")
        for source, name in examples:
            text = (root / "crates" / source).read_text()
            require_test(module, source, text, name)

    # Keep the native picker example while the view exists. The store
    # examples above remain mandatory after the native view retires.
    settings = root / "crates/iptv-app/src/screens/settings_view"
    for source in settings.rglob("*.rs"):
        text = source.read_text()
        if re.search(r"\bfn\s+vpn_server_picker\s*\(", text):
            require_test(
                "SettingsEditorVpn", source, text,
                "a_vpn_link_is_checked_then_its_servers_are_picked_and_saved",
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory-only", action="store_true")
    args = parser.parse_args()
    inventory(ROOT)
    if not args.inventory_only:
        antt_contracts.verify(ROOT / PROJECT, antt_contracts.checker(), CLAIMS, MUTATIONS)
