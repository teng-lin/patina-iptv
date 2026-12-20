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


def _negative_observer(prefix, visible, changes, accepted):
    # Every prefix starts at the same baseline. The AnTT constructors
    # enforce legal event order independently of the table's output cells.
    state, reach = 'initialNegative', 'neg_start'
    for event in prefix[1:]:
        state, reach = {
            'C': (f'(changeSource {state} 0)', f'(neg_clear {reach} refl refl)'),
            'R': (f'(changeSource {state} 1)', f'(neg_restore {reach} refl refl)'),
            'F': (f'(finishSource {state})', f'(neg_finish {reach} refl)'),
            'D': (f'(drainSource {state})', f'(neg_drain {reach})'),
        }[event]
    name = f'negative_{prefix}'
    claim, proof = f'NoChange {name}', '(refl, refl)'
    if accepted == '0':
        claim, proof = f'¬ (NoChange {name})', 'λ h. omega (h.0, h.1)'
    return f"""
abbrev {name} : NegativeState
{name} = {state}

pub trace_{name} : NegativeReach {name} × ({name}.visible ≡ {visible}) ×
  ({name}.changes ≡ {changes}) × ({claim})
trace_{name} = ({reach}, refl, refl, {proof})
"""


def _render_observer(rows):
    proofs = []
    prev, reachable = "initPlayerObs", "rr_init"
    for line, (prefix, engine, observer, ready) in enumerate(rows, 1):
        if prefix.startswith('N'):
            proofs.append(_negative_observer(prefix, engine, observer, ready))
            continue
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


def _render_dispatch(rows):
    events = {'T': 'deTickBefore', 'L': 'deReachDeadline', 'A': 'deDispatchAux', 'Q': 'dePublishAux'}
    verdicts = ('dvQuietBeforeDeadline', 'dvQuietAfterDeadline',
                'dvDispatchedBeforeDeadline', 'dvDispatchedAfterDeadline')
    proofs = []
    for idx, (trace, main, aux, published) in enumerate(rows, 1):
        path = '[]' if trace == '-' else '[ ' + ', '.join(events[ch] for ch in trace) + ' ]'
        proofs.append(f"""
pub trace_dispatch_{idx} :
  let s = runDispatch {path} in
  (classifySurface mainSurf s ≡ {verdicts[int(main)]}) ×
  (classifySurface auxSurf s ≡ {verdicts[int(aux)]}) × (s.opensAux ≡ {published})
unfolding runDispatchFrom
trace_dispatch_{idx} = (refl, refl, refl)
""")
    return "\n".join(proofs)


def _render_overlap(rows):
    events = {
        'P': 'parkOld', 'N': 'startNew', 'R': 'releaseOld', 'A': 'receiveOld',
        'B': 'parkNew', 'S': 'releaseNew', 'C': 'receiveNew',
    }
    proofs = []
    for idx, (trace, *bits) in enumerate(rows, 1):
        path = '[]' if trace == '-' else '[ ' + ', '.join(events[ch] for ch in trace) + ' ]'
        facts = ', '.join(_BOOLS[b] for b in bits)
        proofs.append(f"""
pub trace_overlap_{idx} : importFacts (runImports initialImports {path}) ≡ ({facts})
unfolding runImports
trace_overlap_{idx} = refl
""")
    return "\n".join(proofs)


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


def _render_release(rows):
    # Failure paths have the same status, but use different transition constructors.
    steps = {
        "HD": "rf_step held (sf_fail_on_drop h refl refl)",
        "HT": "rf_step held (sf_fail_on_timeout h refl refl)",
        "HRP": "rf_step (rf_step held (sf_explicit_release h refl)) (sf_reply_on_release (record h { explicitRelease = true }) refl refl)",
    }
    proofs = []
    for i, (trace, released, status) in enumerate(rows, 1):
        reply = {"503": "rep503Empty", "200": "rep200Xml"}[status]
        proofs.append(f"""
pub trace_release_{i} : ReachFailClosed (record {{ phase = spReplied; explicitRelease = {_BOOLS[released]}; reply = {reply} }})
unfolding initGuide
trace_release_{i} =
  let h = record initGuide {{ phase = spHeld }} in
  let held : ReachFailClosed h = rf_step rf_init (sf_enter_hold initGuide refl) in
  {steps[trace]}
""")
    return "\n".join(proofs)


def _render_socket(rows):
    proofs = []
    for i, (trace, ticks, remaining, stalled, outcome) in enumerate(rows, 1):
        start = "initHealthyIo" if trace[0] == "H" else "initStalledIo"
        value = f"rh_init {start}"
        if len(trace) > 1:
            prev = f"io_{i - 1}"
            step = {
                "P": f"sh_io_progress {prev} {remaining} refl refl refl",
                "C": f"sh_io_complete {prev} refl refl",
                "A": f"sh_stalled_advance {prev} refl refl",
                "T": f"sh_timeout_fires {prev} refl omega",
            }[trace[-1]]
            value = f"rh_step trace_socket_{i - 1} ({step})"
        result = {"0": "outRunning", "1": "outCompleted", "2": "outTimedOut"}[outcome]
        proofs.append(f"""
abbrev io_{i} : TokioIoState
io_{i} = record {{ vTime = {ticks}; ioRemaining = {remaining}; ioStalled = {_BOOLS[stalled]}; outcome = {result} }}

pub trace_socket_{i} : ReachHandshake {start} io_{i}
unfolding {start}
trace_socket_{i} = {value}
""")
    return "\n".join(proofs)


def _render_space(rows):
    proofs = []
    for i, (_, free, airing, duration, admitted) in enumerate(rows, 1):
        if int(airing) < 60:
            window, choose = "durNone", "window_fallback"
        else:
            window, choose = f"(durSome {airing})", "window_airing"
        start = f"(initCap {free} {window})"
        step, outcome = ("sc_admit", "aoAdmitted") if admitted == "1" else ("sc_refuse", "aoRefused")
        proofs.append(f"""
pub trace_space_{i} : RecordWindow {airing} {window} × ReachableCap {start} (record {start} {{ outcome = {outcome} {duration} }})
unfolding initCap effectiveDuration fallbackDuration
trace_space_{i} = ({choose} {airing} omega, rcap_step (rcap_init {start}) ({step} {start} refl omega))
""")
    return "\n".join(proofs)


def _render_image(rows):
    proofs = []
    for i, (trace, attached, registered, locked, phase) in enumerate(rows, 1):
        prev = f"dmg_{i - 1}"
        value = "rds_init initDmg"
        if trace != "-":
            step = {
                "D": f"sds_detach {prev} refl refl",
                "G": f"sds_os_deregister {prev} refl refl",
                "U": f"sds_os_unlock {prev} refl refl",
                "R": f"sds_reuse {prev} refl refl refl refl",
            }[trace[-1]]
            value = f"rds_step trace_image_{i - 1} ({step})"
        result = {"0": "dpActive", "1": "dpDetached", "2": "dpReusedClean"}[phase]
        proofs.append(f"""
abbrev dmg_{i} : DmgState
dmg_{i} = record {{ attached = {_BOOLS[attached]}; registered = {_BOOLS[registered]};
                   backing_locked = {_BOOLS[locked]}; phase = {result} }}

pub trace_image_{i} : ReachableDmgSafe initDmg dmg_{i}
unfolding initDmg
trace_image_{i} = {value}
""")
    return "\n".join(proofs)


def _render_metadata(rows):
    proofs = []
    for i, (trace, written, cached, ready, missed) in enumerate(rows, 1):
        # The shared write prefix must be reachable by both protocols.
        directory = "ReachableDirObs initWinObs"
        handle = "ReachableHandleObs initWinObs"
        claim, value = {
            "-": (f"{directory} win_{i} × {handle} win_{i}", "(rdo_init initWinObs, rho_init initWinObs)"),
            "W": (f"{directory} win_{i} × {handle} win_{i}",
                  "(rdo_step trace_metadata_1.0 (sdo_write_stale win_1 188 refl), "
                  "rho_step trace_metadata_1.1 (sho_write_stale win_1 188 refl))"),
            "WD": (f"{directory} win_{i}", "rdo_step trace_metadata_2.0 (sdo_poll_stale_miss win_2 omega omega)"),
            "WH": (f"{handle} win_{i}", "rho_step trace_metadata_2.1 (sho_poll_handle_hit win_2 omega)"),
        }[trace]
        proofs.append(f"""
abbrev win_{i} : WinObsState
win_{i} = record {{ writer_open = true; written_bytes = {written}; dir_len = {cached};
                   observed_ready = {_BOOLS[ready]}; stale_miss = {_BOOLS[missed]} }}

pub trace_metadata_{i} : {claim}
unfolding initWinObs
trace_metadata_{i} = {value}
""")
    return "\n".join(proofs)


def render(module, rows):
    """Return an AnTT appendix proving every row in `rows` against `module`'s existing definitions."""
    renderers = {
        "Target": _render_target,
        "Teardown": _render_teardown,
        "Clock": _render_clock,
        "Freshness": _render_freshness,
        "Observer": _render_observer,
        "Release": _render_release,
        "Socket": _render_socket,
        "Report": _render_report,
        "Overlap": _render_overlap,
        "Dispatch": _render_dispatch,
        "Space": _render_space,
        "Image": _render_image,
        "Metadata": _render_metadata,
        "Hooks": _render_hooks,
    }
    if module not in renderers:
        raise ValueError(f"unsupported module {module!r}")
    return renderers[module](rows)
