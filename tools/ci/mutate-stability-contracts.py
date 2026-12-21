#!/usr/bin/env python3
"""Run targeted semantic proof mutations against the stability AnTT contracts."""
import argparse
from dataclasses import dataclass
import importlib.util
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_TIMEOUT = 120
SYNTAX_OR_TOOL_ERROR = re.compile(r"\b(?:Parse|Layout|Scope):|ResourceLimit|docker:")
SEMANTIC_REJECTION = re.compile(r"\b(?:TypeMismatch|Omega|Grind|DependsOnUnadmitted)\b")


@dataclass(frozen=True)
class Mutation:
    name: str
    module: str
    rel_path: str
    old: str
    new: str
    expected_rejections: tuple[str, ...]
    description: str


MUTATIONS = (
    Mutation(
        name="clock-frozen-advances-time",
        module="Clock",
        rel_path="src/Clock.antt",
        old="  c3f_real_time_poll : (s : Cat3State) → s.waitDone ≡ false\n    → StepCat3Frozen s s",
        new="  c3f_real_time_poll : (s : Cat3State) → s.waitDone ≡ false\n    → StepCat3Frozen s (record s { appTime = suc s.appTime })",
        expected_rejections=("cat3_frozen_cannot_trigger_timer_dependent_work", "cat3_frozen_clock_positive"),
        description="Allow frozen-clock external poll to advance simulated appTime",
    ),
    Mutation(
        name="clock-ignore-progress-stamp",
        module="Clock",
        rel_path="src/Clock.antt",
        old="cond (leb fetched now) (leb advanced now) false",
        new="cond (leb fetched now) true false",
        expected_rejections=("cat3_guide_rejects_either_future", "cat3_guide_gate_iff"),
        description="Accept guide progress from the future",
    ),
    Mutation(
        name="report-freeze-import",
        module="Report",
        rel_path="src/Report.antt",
        old="cat8_skew_importStamp t0 d = t0 + d",
        new="cat8_skew_importStamp t0 d = t0",
        expected_rejections=("cat8_skew_crosses",),
        description="Assume a paused consumer also freezes host timestamps",
    ),
    Mutation(
        name="socket-handshake-advances-when-healthy",
        module="Socket",
        rel_path="src/Socket.antt",
        old="  sh_io_progress : (s : TokioIoState) → (n : ℕ) → s.outcome ≡ outRunning → s.ioStalled ≡ false → s.ioRemaining ≡ suc n\n    → StepHandshake s (record s { ioRemaining = n })",
        new="  sh_io_progress : (s : TokioIoState) → (n : ℕ) → s.outcome ≡ outRunning → s.ioStalled ≡ false → s.ioRemaining ≡ suc n\n    → StepHandshake s (record s { ioRemaining = n; vTime = suc s.vTime })",
        expected_rejections=("cat7_handshake_no_premature_timeout", "cat7_handshake_healthy_completes"),
        description="Advance virtual clock during healthy Socket handshake I/O progress",
    ),
    Mutation(
        name="observer-dispatch-drops-aux-count",
        module="Observer",
        rel_path="src/Observer.antt",
        old="stepDispatch deDispatchAux s =\n  record s { dispatchesAux = suc s.dispatchesAux; pendingAux = suc s.pendingAux }",
        new="stepDispatch deDispatchAux s =\n  record s { pendingAux = suc s.pendingAux }",
        expected_rejections=("cat5_dispatch_surface_safe", "cat5_opens_hides_pending_dispatch"),
        description="Drop auxiliary surface dispatch increment (pre-#1319 main-only counter)",
    ),
    Mutation(
        name="report-rearm-clears-release",
        module="Report",
        rel_path="src/Report.antt",
        old="fixed hold s = record s { closed = true }",
        new="fixed hold s = record s { closed = true; releasedOnce = false }",
        expected_rejections=("report_order", "rearm_control"),
        description="Clear original worker release state when a subsequent hold rearms the gate",
    ),
)


def load_contracts():
    ci_dir = str(ROOT / "tools/ci")
    if ci_dir not in sys.path:
        sys.path.insert(0, ci_dir)
    path = ROOT / "tools/ci/stability-contracts.py"
    spec = importlib.util.spec_from_file_location("stability_contracts", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def apply_mutation(project, mutation):
    target = project / mutation.rel_path
    text = target.read_text(encoding="utf-8")
    count = text.count(mutation.old)
    if count != 1:
        raise ValueError(
            f"mutation {mutation.name}: expected 1 match in {mutation.rel_path}, found {count}"
        )
    target.write_text(text.replace(mutation.old, mutation.new, 1), encoding="utf-8")


def verify_mutation_rejection(mutation, returncode, output):
    if returncode == 0:
        raise ValueError(f"mutation {mutation.name}: mutant survived (exit 0)")
    if returncode != 1:
        raise ValueError(
            f"mutation {mutation.name}: expected AnTT refusal exit 1, got {returncode}"
        )
    if SYNTAX_OR_TOOL_ERROR.search(output):
        raise ValueError(
            f"mutation {mutation.name}: rejected due to syntax/scope/tool error rather than proof failure"
        )
    summary = re.search(
        rf"^src/{mutation.module}\.antt: \d+ declaration\(s\) admitted, ([1-9]\d*) rejected, 0 with holes$",
        output,
        re.M,
    )
    if not summary:
        raise ValueError(
            f"mutation {mutation.name}: expected clean rejection count in src/{mutation.module}.antt"
        )
    semantic_lines = [
        line for line in output.splitlines()
        if line.startswith(f"src/{mutation.module}.antt:") and SEMANTIC_REJECTION.search(line)
    ]
    if not semantic_lines:
        raise ValueError(
            f"mutation {mutation.name}: no semantic rejection diagnostic found in src/{mutation.module}.antt"
        )
    joined = "\n".join(semantic_lines)
    for theorem in mutation.expected_rejections:
        if not re.search(rf"\b{re.escape(theorem)}\b", joined):
            raise ValueError(
                f"mutation {mutation.name}: intended theorem {theorem} was not rejected"
            )
    return int(summary.group(1))


def select_mutations(names):
    if not names:
        return list(MUTATIONS)
    by_name = {m.name: m for m in MUTATIONS}
    selected = []
    for name in names:
        if name not in by_name:
            raise ValueError(f"unknown mutation {name!r}; available: {sorted(by_name)}")
        selected.append(by_name[name])
    return selected


def run_suite(root=ROOT, names=None, timeout=DEFAULT_TIMEOUT, runner=None, contracts=None):
    contracts = contracts or load_contracts()
    selected = select_mutations(names)
    tables = contracts.inventory(root)
    check_fn = runner or (lambda proj: contracts.check(proj, timeout=timeout))

    # 1. Require a passing baseline before running any mutations.
    with tempfile.TemporaryDirectory(prefix="patina-mut-baseline-") as tmp:
        project = contracts.prepare_project(root, tables, tmp)
        baseline = check_fn(project)
    if baseline.returncode != 0:
        raise ValueError(
            f"baseline check failed (exit {baseline.returncode}); refusing to run mutations"
        )
    contracts.verify(baseline.stdout)

    # 2. Run each targeted mutation in its own isolated temp copy.
    results = []
    for mutation in selected:
        with tempfile.TemporaryDirectory(prefix=f"patina-mut-{mutation.name}-") as tmp:
            project = contracts.prepare_project(root, tables, tmp)
            apply_mutation(project, mutation)
            res = check_fn(project)
        rejected = verify_mutation_rejection(mutation, res.returncode, res.stdout)
        results.append((mutation.name, mutation.module, rejected, mutation.expected_rejections))
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--list", action="store_true", help="list configured proof mutations and exit")
    parser.add_argument("--only", action="append", default=[], help="run only the named mutation(s)")
    parser.add_argument("--timeout", type=int, default=DEFAULT_TIMEOUT, help="per-check timeout in seconds")
    args = parser.parse_args()
    if args.list:
        for m in MUTATIONS:
            print(f"{m.name}\t{m.module}\t{','.join(m.expected_rejections)}\t{m.description}")
        return 0
    try:
        results = run_suite(names=args.only or None, timeout=args.timeout)
    except (ValueError, subprocess.TimeoutExpired) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    for name, module, rejected, theorems in results:
        print(f"MUTATION CAUGHT {name} ({module}): {rejected} rejected -> {', '.join(theorems)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
