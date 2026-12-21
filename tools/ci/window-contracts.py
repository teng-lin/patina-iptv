"""Check the desktop window design and its negative controls in the pinned AnTT image."""
import argparse
from pathlib import Path

import antt_contracts

ROOT = Path(__file__).resolve().parents[2]
PROJECT = ROOT / "contracts/windows"
CLAIMS = {
    "Lifecycle": (
        "slot_only_stale_completion_corrupts_replacement",
        "close_original_preserves_survivor_control",
        "reopen_ignores_stale_and_accepts_fresh_control",
        "symmetry_run", "close_preserves_survivor", "lifecycle_safe",
        "retired_reply_is_noop", "closed_reply_is_noop", "reply_preserves_peer",
        "unkeyed_close_reply_kills_replacement", "reopen_cancels_pending_close_witness",
        "legitimate_last_close_succeeds", "cancelled_close_reply_is_noop",
        "mismatched_close_reply_is_noop", "last_close_safe",
    ),
    "Settings": (
        "cx_naive_stale_whole_snapshot_clobbers", "success_two_windows_converge",
        "stale_same_key_conflict", "different_keys_compose", "different_keys_commute",
        "persist_fail_preserves_owner", "persist_fail_fresh_outcome",
        "out_of_order_snapshot_monotone", "stale_snapshot_ignored", "conditional_convergence",
        "stale_failure_preserves_newer_effective", "current_failure_restores_durable",
        "stale_save_does_not_regress_durable", "newer_save_advances_durable",
        "control_stale_failure_keeps_newer_edit", "control_current_failure_restores_durable",
        "cx_unguarded_rollback_clobbers_newer_edit",
    ),
}
MUTATIONS = (
    ("Lifecycle", "(eqb st.pendingId rid)", "true", "mismatched_close_reply_is_noop"),
    ("Lifecycle", "(eqb sl.gen g)", "true", "reopen_ignores_stale_and_accepts_fresh_control"),
    ("Settings", "(eqb expectedRev (keyRev s k))", "true", "stale_same_key_conflict"),
    ("Settings", "cond (ltb incoming.snapRev view.snapRev) view incoming", "incoming",
     "success_two_windows_converge"),
    ("Settings", "(eqb st.changed rev)", "true", "stale_failure_preserves_newer_effective"),
    ("Settings", "(ltb st.savedRev rev)", "true", "stale_save_does_not_regress_durable"),
)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory-only", action="store_true")
    args = parser.parse_args()
    antt_contracts.inventory(PROJECT, CLAIMS)
    if not args.inventory_only:
        antt_contracts.verify(PROJECT, antt_contracts.checker(), CLAIMS, MUTATIONS)
