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


def _render_target(rows):
    proofs = []
    seen = {}
    for line, (trace, visible, saw_ready, allowed) in enumerate(rows, 1):
        state = f"target_{line}"
        if trace == "-":
            reachable = "rc1is_init"
        else:
            prev, prev_reach = seen[trace[:-1] or "-"]
            step = {"P": "c1is_populate", "C": "c1is_check_ready", "R": "c1is_replace_target"}[trace[-1]]
            reachable = f"rc1is_step {prev_reach} ({step} {prev} refl)"
        dispatched = f"record {state} {{ dispatchedTarget = 1 }}"
        claim = f"StepCat1IdSafe {state} ({dispatched})"
        if allowed == "1":
            proof = f"c1is_checked_dispatch {state} refl refl"
        else:
            claim = f"¬ ({claim})"
            proof = f"λ st. omega (target_dispatch_only {state} ({dispatched}) refl refl st)"
        proofs.append(f"""
abbrev {state} : Cat1IdState
{state} = record {{ intendedTarget = 1; visibleTarget = {visible};
                    sawReady = {_BOOLS[saw_ready]}; dispatchedTarget = 0 }}

pub trace_target_{line} : ReachableCat1IdSafe {state} × ({claim})
unfolding initCat1Id
trace_target_{line} = ({reachable}, {proof})
""")
        seen[trace] = (state, f"trace_target_{line}.0")
    return "\n".join(proofs)


def _render_teardown(rows):
    proofs = []
    seen = {}
    for line, (trace, player_id, compact_ready, allowed) in enumerate(rows, 1):
        state = f"teardown_{line}"
        if trace == "-":
            reachable = "rc2is_init"
        else:
            prev, prev_reach = seen[trace[:-1] or "-"]
            step = {"S": "c2is_complete_same", "R": "c2is_complete_replaced"}[trace[-1]]
            reachable = f"rc2is_step {prev_reach} ({step} {prev} refl)"
        asserted = f"record {state} {{ assertedCompact = true }}"
        claim = f"StepCat2IdSafe {state} ({asserted})"
        if allowed == "1":
            proof = f"c2is_assert_with_id {state} refl refl refl"
        else:
            claim = f"¬ ({claim})"
            contradiction = "grind_qf only (p.0)" if compact_ready == "0" else "omega p.1"
            proof = f"λ st. let p = teardown_assert_only {state} ({asserted}) refl refl st in {contradiction}"
        proofs.append(f"""
abbrev {state} : Cat2IdState
{state} = record {{ playerId = {player_id}; compactReady = {_BOOLS[compact_ready]}; assertedCompact = false }}

pub trace_teardown_{line} : ReachableCat2IdSafe {state} × ({claim})
unfolding initCat2Id
trace_teardown_{line} = ({reachable}, {proof})
""")
        seen[trace] = (state, f"trace_teardown_{line}.0")
    return "\n".join(proofs)


def _render_clock(rows):
    proofs = []
    frozen_seen = {}
    advancing_seen = {}
    for line, (trace, app_time, published, expired, done) in enumerate(rows, 1):
        state = f"clock_{line}"
        if trace == "-":
            ty = f"ReachableCat3Frozen {state} × ReachableCat3Advancing {state}"
            val = "(rc3f_init, rc3a_init)"
            frozen_seen["-"] = (state, f"trace_clock_{line}.0")
            advancing_seen["-"] = (state, f"trace_clock_{line}.1")
        elif trace.startswith("P"):
            prev, prev_reach = frozen_seen[trace[:-1] or "-"]
            if trace.endswith("P"):
                step = f"c3f_real_time_poll {prev} refl"
            elif trace.endswith("W"):
                step = f"c3f_worker_publish {prev} refl"
            else:
                step = f"c3f_finish {prev} refl refl"
            ty = f"ReachableCat3Frozen {state}"
            val = f"rc3f_step {prev_reach} ({step})"
            frozen_seen[trace] = (state, f"trace_clock_{line}")
        else:
            prev, prev_reach = advancing_seen[trace[:-1] or "-"]
            if trace.endswith("T"):
                ctor = "c3a_tick_below" if len(trace) < 5 else "c3a_tick_expire"
                step = f"{ctor} {prev} refl omega"
            elif trace.endswith("W"):
                step = f"c3a_worker_publish {prev} refl"
            else:
                step = f"c3a_finish {prev} refl refl"
            ty = f"ReachableCat3Advancing {state}"
            val = f"rc3a_step {prev_reach} ({step})"
            advancing_seen[trace] = (state, f"trace_clock_{line}")
        proofs.append(f"""
abbrev {state} : Cat3State
{state} = record {{ appTime = {app_time}; workerPublished = {_BOOLS[published]};
                    timerExpired = {_BOOLS[expired]}; waitDone = {_BOOLS[done]} }}

pub trace_clock_{line} : {ty}
unfolding initCat3
trace_clock_{line} = {val}
""")
    return "\n".join(proofs)


def render(module, rows):
    """Return an AnTT appendix proving every row in `rows` against `module`'s existing definitions."""
    if module == "Target":
        return _render_target(rows)
    if module == "Teardown":
        return _render_teardown(rows)
    if module == "Clock":
        return _render_clock(rows)
    if module == "Freshness":
        return _render_freshness(rows)
    if module == "Observer":
        return _render_observer(rows)
    if module == "Report":
        return _render_report(rows)
    if module == "Hooks":
        return _render_hooks(rows)
    raise ValueError(f"unsupported module {module!r}")
