"""Check the desktop window design and its negative controls in the pinned AnTT image."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import shutil
import tempfile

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


def inventory(project):
    config = json.loads((project / "antt-project.json").read_text())
    if config.get("axioms") or config.get("native-extensions") != ["nat"]:
        raise ValueError("unexpected AnTT trust settings")
    src = project / "src"
    modules = re.findall(r"^pub mod (\w+)$", (src / "Lib.antt").read_text(), re.M)
    if modules != list(CLAIMS):
        raise ValueError("check both window modules")
    for module, claims in CLAIMS.items():
        text = (src / f"{module}.antt").read_text()
        for claim in claims:
            if not re.search(rf"^pub {claim}\s*:", text, re.M):
                raise ValueError(f"missing {module}.{claim}")


def verify(project, check):
    baseline = check(project)
    print(baseline.stdout, end="")
    baseline.check_returncode()
    for module in CLAIMS:
        if not re.search(rf"^src/{module}\.antt: [1-9]\d* declaration\(s\) admitted, "
                         r"0 rejected, 0 with holes$", baseline.stdout, re.M):
            raise ValueError(f"incomplete proof check for {module}")
    for module, old, new, theorem in MUTATIONS:
        with tempfile.TemporaryDirectory() as tmp:
            copy = shutil.copytree(project, Path(tmp) / "windows")
            path = copy / "src" / f"{module}.antt"
            text = path.read_text()
            if text.count(old) != 1:
                raise ValueError(f"ambiguous mutation for {theorem}")
            path.write_text(text.replace(old, new))
            result = check(copy)
        expected = rf"^src/{module}\.antt:\d+:\d+: (TypeMismatch|NoProofFound): in `{theorem}`:"
        if result.returncode != 1 or not re.search(expected, result.stdout, re.M):
            raise ValueError(f"expected semantic rejection of {theorem}\n{result.stdout}")
        print(f"Mutation caught by {module}.{theorem}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory-only", action="store_true")
    args = parser.parse_args()
    inventory(PROJECT)
    if not args.inventory_only:
        # Reuse the repository's image digest, read-only mount and isolated runner.
        spec = importlib.util.spec_from_file_location("stability", Path(__file__).with_name("stability-contracts.py"))
        stability = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(stability)
        verify(PROJECT, stability.check)
