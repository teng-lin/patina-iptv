#!/usr/bin/env python3
"""Check the stability guide, its executable examples and its AnTT contracts together."""
import argparse
import itertools
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import trace_proofs

ROOT = Path(__file__).resolve().parents[2]
PROJECT = Path("contracts/stability")
# ghcr.io/ngomes82/rattle-toolchain:0.1 (Linux amd64)
IMAGE = "ghcr.io/ngomes82/rattle-toolchain@sha256:501c5389f850cc1356c63205587d2d76e04bedc8c134a5a1dbdc0458b72d5972"
APP = 'crates/iptv-app/tests/app/'
# Guide category, module, counterexample, positive control, safety theorem, executable example.
CONTRACTS = [
    (1, 'Target', 'cat1_split_check_then_replace_hits_wrong_target', 'cat1_id_positive_example', 'cat1_id_safe',
     'crates/iptv-app/src/guide/grid.rs', 'target_traces_match_shared_contract'),
    (2, 'Teardown', 'cat2_compact_only_misses_replacement_player', 'cat2_id_positive_example', 'cat2_id_safe',
     APP + 'pip_control.rs', 'picture_in_picture_turns_the_main_window_into_the_compact_window_on_the_same_player'),
    (3, 'Clock', 'cat3_advancing_clock_expires_timer', 'cat3_frozen_clock_positive', 'cat3_frozen_clock_safe',
     APP + 'headless_contract.rs', 'clock_traces_distinguish_worker_polls_from_app_time'),
    (4, 'Freshness', 'cat4_stale_level_false_pass', 'cat4_req_id_positive_example', 'cat4_req_id_safe',
     APP + 'headless_contract.rs', 'a_stale_toast_cannot_prove_the_second_attempt_finished'),
    (5, 'Observer', 'cat5_neighbor_wait_reads_stale_observer', 'cat5_recorded_wait_succeeds_fresh', 'cat5_recorded_wait_safe',
     APP + 'recorded.rs', 'observer_wait_replays_tune_prefixes'),
    (6, 'Release', 'cat6_timeout_sends_200_xml', 'cat6_explicit_release_serves_200', 'cat6_fail_closed_safe',
     'crates/iptv-runtime/tests/it/foundation_repair_fences.rs',
     'held_guide_requires_explicit_release_and_fails_closed_on_drop_or_timeout'),
    (7, 'Socket', 'cat7_decoupled_pace_premature_timeout', 'cat7_handshake_healthy_completes', 'cat7_handshake_no_premature_timeout',
     'crates/iptv-net/src/live/tests.rs', 'silent_ts_socket_triggers_in_place_reopen'),
    (8, 'Report', 'duplicate_breaks_accounting', 'rearm_control', 'report_order',
     'crates/iptv-runtime/src/workers.rs', 'report_hold_traces_match_shared_contract'),
    (9, 'Space', 'cat9_fallback_hour_refused', 'cat9_short_airing_admitted', 'cat9_budget_admitted_safe',
     APP + 'sports_cast_pins.rs', 'a_sports_main_start_while_a_recording_holds_the_account_says_so'),
    (10, 'Image', 'cat10_reuse_after_detach_only_hits_busy', 'cat10_bounded_release_reuses_cleanly', 'cat10_bounded_release_safe',
     'tools/ci/test-macos-dmg.py', 'test_verify_detaches_the_created_image_before_acquiring_the_lock'),
    (11, 'Metadata', 'cat11_dir_entry_misses_live_media', 'cat11_handle_observes_live_media', 'cat11_handle_protocol_safe',
     APP + 'two_roots.rs', 'the_shared_recorder_keeps_its_inhibitor_until_capture_stops'),
    (12, 'Hooks', 'shared_overwrite', 'distinct_control', 'isolation',
     APP + 'headless_contract.rs', 'worker_gates_replay_hooks_contract_traces'),
]


def prefixes(events):
    return [''.join(seq) or '-' for size in range(5) for seq in itertools.product(events, repeat=size)]


# Columns are single characters. Validate before interpolating anything into AnTT.
# Check all checkpoints along both clock paths, sharing the initial row.
CLOCK_PATHS = ['-'] + [path[:i] for path in ('PPPPPWF', 'TTTTTWF') for i in range(1, len(path) + 1)]
ORDERED = {'Target', 'Teardown', 'Clock', 'Freshness', 'Observer'}
TABLES = {
    'Target': (['-', 'P', 'PC', 'PR', 'PCR'], ('012', '01', '01')),
    'Teardown': (['-', 'S', 'R'], ('12', '01', '01')),
    'Clock': (CLOCK_PATHS, ('012345', '01', '01', '01')),
    'Freshness': (['-', 'I', 'ID', 'IDI', 'IDID'], ('012', '012', '01', '01')),
    'Observer': (['-', 'O', 'OB'], ('12', '12', '01')),
    'Report': (prefixes(trace_proofs.REPORT_EVENTS), ('01',) * 4),
    'Hooks': ([t for t in prefixes('ABXY') if t.count('A') <= 1 and t.count('B') <= 1], ('012', '012')),
}


def read_traces(project, module):
    expected, columns = TABLES[module]
    path = project / f'{module.lower()}-traces.tsv'
    missing = set(expected)
    rows = []
    for number, line in enumerate(path.read_text(encoding='ascii').splitlines(), 1):
        trace, *values = line.split('\t')
        if (trace not in missing or len(values) != len(columns)
                or any(len(v) != 1 or v not in domain for v, domain in zip(values, columns))):
            raise ValueError(f'{path}:{number}: invalid or duplicate {module.lower()} trace {line!r}')
        missing.remove(trace)
        rows.append((trace, *values))
    if missing:
        raise ValueError(f'missing {module.lower()} traces: {sorted(missing)}')
    if module in ORDERED and [row[0] for row in rows] != expected:
        raise ValueError(f'{path}: expected prefixes in order {expected}')
    return rows


def inventory(root):
    """Fail even when a deleted module would leave a well-typed, smaller project."""
    project = root / PROJECT
    config = json.loads((project / 'antt-project.json').read_text())
    if config.get('axioms') or config.get('native-extensions') != ['nat']:
        raise ValueError('unexpected AnTT trust settings')
    guide = (root / 'docs/test-stability.md').read_text().split('## Recurring Flake Categories\n')[1].split('\n## ')[0]
    categories = [int(n) for n in re.findall(r'^### (\d+)\. ', guide, re.M)]
    if categories != [row[0] for row in CONTRACTS]:
        raise ValueError(f'update the contract inventory for guide categories {categories}')
    src = project / 'src'
    modules = re.findall(r'^pub mod (\w+)$', (src / 'Lib.antt').read_text(), re.M)
    if modules != [row[1] for row in CONTRACTS] or set(src.glob('*.antt')) != {
        src / f'{name}.antt' for name in ['Lib', *modules]
    }:
        raise ValueError('register every stability module in Lib.antt and CONTRACTS in guide order')
    for number, module, bad, good, safety, path, test in CONTRACTS:
        text = (src / f'{module}.antt').read_text()
        for claim in (bad, good, safety):
            if not re.search(rf'^pub {claim}\s*:', text, re.M):
                raise ValueError(f'category {number} missing {module}.{claim}')
        source = (root / path).read_text()
        if not re.search(rf'^\s*(?:async )?(?:fn|def) {test}\(', source, re.M):
            raise ValueError(f'category {number} missing {path}::{test}')
        if module in TABLES and f'contracts/stability/{module.lower()}-traces.tsv' not in source:
            raise ValueError(f'category {number} missing {module} replay input in {path}')
    return {module: read_traces(project, module) for module in TABLES}


def check(project):
    # Mount the proof project alone. No network or writes during checking.
    return subprocess.run([
        'docker', 'run', '--rm', '--network=none', '--read-only', '--cap-drop=ALL',
        '--security-opt=no-new-privileges', '-v', f'{project}:/work:ro', '-w', '/work',
        IMAGE, 'antt', 'check', '--no-cache', 'src',
    ], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=300)


def verify(output):
    for number, module, _, _, safety, _, _ in CONTRACTS:
        if not re.search(rf'^src/{module}\.antt: [1-9]\d* declaration\(s\) admitted, 0 rejected, 0 with holes$', output, re.M):
            raise ValueError(f'no clean checker result for category {number} ({module})')
        print(f'{number:02} {module}: {safety} checked')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inventory-only', action='store_true', help='check links without running AnTT')
    args = parser.parse_args()
    tables = inventory(ROOT)
    if not args.inventory_only:
        # Local definitions unfold in their own modules. Keep temporary proofs out of the source tree.
        with tempfile.TemporaryDirectory() as tmp:
            project = shutil.copytree(ROOT / PROJECT, Path(tmp) / 'stability')
            for module, rows in tables.items():
                appendix = trace_proofs.render(module, rows)
                with (project / 'src' / f'{module}.antt').open('a', encoding='utf-8') as target:
                    target.write('\n' + appendix)
            result = check(project)
        print(result.stdout, end='')
        result.check_returncode()
        verify(result.stdout)
        for module, rows in tables.items():
            print(f'{module}: {len(rows)} trace rows checked')


if __name__ == '__main__':
    main()
