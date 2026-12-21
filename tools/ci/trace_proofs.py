"""Render AnTT trace-correspondence appendices for stability contract modules."""

REPORT_EVENTS = {"H": "hold", "R": "release", "W": "wake"}
_BOOLS = {"0": "false", "1": "true"}
_HOOK_EDITS = {
    "A": "put 0 1",
    "B": "put 1 2",
    "X": "take 0",
    "Y": "take 1",
}
_HOOK_CELLS = {
    "0": "empty",
    "1": "receiver 1",
    "2": "receiver 2",
}


def _render_freshness(rows):
    # Each state is the literal row. The step constructor must connect it
    # to the previous row, including the counter and persistent toast.
    proofs = []
    prev, reachable = "initCat4", "rc4s_init"
    for line, (prefix, issued, delivered, toast, ready) in enumerate(rows, 1):
        state = f"fresh_{line}"
        if prefix.endswith("I"):
            reachable = f"rc4s_step {reachable} (c4s_issue {prev} refl refl)"
        elif prefix.endswith("D"):
            reachable = f"rc4s_step {reachable} (c4s_deliver {prev} refl omega)"
        target = f"record {state} {{ assertedOk = true }}"
        claim = f"StepCat4Safe {state} ({target})"
        if ready == "1":
            proof = f"c4s_assert_with_id {state} refl refl refl (λ z. omega z)"
        else:
            claim = f"¬ ({claim})"
            contradiction = "grind_qf only (p.0)" if toast == "0" else "omega p.1"
            proof = f"λ st. let p = freshness_assert_only {state} ({target}) refl st in {contradiction}"
        proofs.append(f"""
abbrev {state} : Cat4State
{state} = record {{ currentReq = {issued}; deliveredReq = {delivered}; toastVisible = {_BOOLS[toast]};
                   idlePlaying = true; attempts = {delivered}; assertedOk = false }}

pub trace_freshness_{line} : ReachableCat4Safe {state} × ({claim})
unfolding initCat4
trace_freshness_{line} = ({reachable}, {proof})
""")
        prev, reachable = state, f"trace_freshness_{line}.0"
    return "\n".join(proofs)


def _render_observer(rows):
    proofs = []
    prev, reachable = "initPlayerObs", "rr_init"
    for line, (prefix, engine, observer, ready) in enumerate(rows, 1):
        state = f"obs_{line}"
        if prefix.endswith("O"):
            reachable = f"rr_step {reachable} (sr_engine_open {prev} refl refl refl)"
        elif prefix.endswith("B"):
            reachable = f"rr_step {reachable} (sr_apply_batch {prev} refl refl)"
        target = f"record {state} {{ readSrc = 2; phase = opDone }}"
        claim = f"StepRecorded {state} ({target})"
        if ready == "1":
            proof = f"sr_recorded_wait {state} refl refl"
        else:
            claim = f"¬ ({claim})"
            proof = f"λ st. omega (observer_wait_only {state} ({target}) refl st)"
        pending = "true" if prefix == "O" else "false"
        proofs.append(f"""
abbrev {state} : PlayerObsState
{state} = record {{ engineOpens = {engine}; engineSrc = {engine}; batchPending = {pending};
                   observerSrc = {observer}; readSrc = 0; phase = opWaiting }}

pub trace_observer_{line} : ReachRecorded {state} × ({claim})
unfolding initPlayerObs
trace_observer_{line} = ({reachable}, {proof})
""")
        prev, reachable = state, f"trace_observer_{line}.0"
    return "\n".join(proofs)


def _render_report(rows):
    lines = ["", "-- Generated trace correspondence equalities (temporary copy only)"]
    for idx, (trace, closed, parked, released_once, waiting) in enumerate(rows, 1):
        if trace == "-":
            ev_list = "[]"
        else:
            ev_list = "[ " + ", ".join(REPORT_EVENTS[ch] for ch in trace) + " ]"
        expected = (
            f"record {{ closed = {_BOOLS[closed]}; parked = {_BOOLS[parked]}; "
            f"releasedOnce = {_BOOLS[released_once]}; waiting = {_BOOLS[waiting]} }}"
        )
        lines.append(f"pub trace_{idx} : runEvents fixed start {ev_list} ≡ {expected}")
        lines.append("unfolding runEvents")
        lines.append(f"trace_{idx} = refl")
        lines.append("")
    return "\n".join(lines)


def _render_hooks(rows):
    lines = ["", "-- Generated Hooks trace correspondence equalities (temporary copy only)"]
    for idx, (trace, cell_a, cell_b) in enumerate(rows, 1):
        if trace != "-" and any(ch not in _HOOK_EDITS for ch in trace):
            raise ValueError(f"Hooks row {idx}: invalid trace {trace!r}")
        if cell_a not in _HOOK_CELLS or cell_b not in _HOOK_CELLS:
            raise ValueError(f"Hooks row {idx}: invalid cell values ({cell_a!r}, {cell_b!r})")
        if trace == "-":
            edits = "[]"
        else:
            edits = "[ " + ", ".join(_HOOK_EDITS[ch] for ch in trace) + " ]"
        lines.append(
            f"pub trace_hooks_{idx} : (applyAll 0 empty {edits} ≡ {_HOOK_CELLS[cell_a]}) × "
            f"(applyAll 1 empty {edits} ≡ {_HOOK_CELLS[cell_b]})"
        )
        lines.append("unfolding applyAll")
        lines.append(f"trace_hooks_{idx} = (refl, refl)")
        lines.append("")
    return "\n".join(lines)


def render(module, rows):
    """Return an AnTT appendix proving every row in `rows` against `module`'s existing definitions."""
    if module == "Freshness":
        return _render_freshness(rows)
    if module == "Observer":
        return _render_observer(rows)
    if module == "Report":
        return _render_report(rows)
    if module == "Hooks":
        return _render_hooks(rows)
    raise ValueError(f"unsupported module {module!r}")
