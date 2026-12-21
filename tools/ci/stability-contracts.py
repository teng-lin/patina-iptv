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
from rust_test_source import mask_rust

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
     'crates/iptv-net/src/live/tests.rs', 'socket_traces_check_progress_and_stall'),
    (8, 'Report', 'duplicate_breaks_accounting', 'rearm_control', 'report_order',
     'crates/iptv-runtime/src/workers.rs', 'report_hold_traces_match_shared_contract'),
    (9, 'Space', 'cat9_fallback_hour_refused', 'cat9_short_airing_admitted', 'cat9_budget_admitted_safe',
     'crates/iptv-app/src/stores/recordings.rs', 'space_traces_match_record_now_admission'),
    (10, 'Image', 'cat10_reuse_after_detach_only_hits_busy', 'cat10_bounded_release_reuses_cleanly', 'cat10_bounded_release_safe',
     'tools/ci/test-macos-dmg.py', 'test_cleanup_waits_for_the_read_only_helper_to_release_its_lock'),
    (11, 'Metadata', 'cat11_dir_entry_misses_live_media', 'cat11_handle_observes_live_media', 'cat11_handle_protocol_safe',
     APP + 'two_roots.rs', 'metadata_traces_observe_the_open_recording'),
    (12, 'Hooks', 'shared_overwrite', 'distinct_control', 'isolation',
     APP + 'headless_contract.rs', 'worker_gates_replay_hooks_contract_traces'),
]


def prefixes(events):
    return [''.join(seq) or '-' for size in range(5) for seq in itertools.product(events, repeat=size)]


# Whitelist complete tokens before interpolation. A string domain lists single characters.
SPACE_INPUTS = dict(zip('ABCDEFGH', [
    ('700', '0'), ('700', '600'), ('599', '600'), ('600', '600'),
    ('3599', '0'), ('3600', '0'), ('60', '59'), ('60', '60'),
], strict=True))
# Check all checkpoints along both clock paths, sharing the initial row.
CLOCK_PATHS = ['-'] + [path[:i] for path in ('PPPPPWF', 'TTTTTWF') for i in range(1, len(path) + 1)]
ORDERED = {'Target', 'Teardown', 'Clock', 'Freshness', 'Observer', 'Socket', 'Image', 'Metadata', 'Overlap', 'Dispatch'}
NEGATIVE_PATHS = [
    'N', 'NF', 'NFD', 'ND', 'NDC', 'NDCF', 'NDCFD', 'NC', 'NCF', 'NCFD',
    'NCR', 'NCRF', 'NCRFD', 'NCD', 'NCDR', 'NCDRD', 'NCDRDF', 'NCDRDFD',
]
NEGATIVE_CLAIMS = (
    'cat5_finished_before_delivery', 'cat5_restored_snapshot',
    'cat5_unchanged_accepted', 'cat5_negative_safe',
)
DISPATCH_TEST = APP + 'guide_player_windows.rs'
DISPATCH_CLAIMS = (
    'cat5_opens_hides_pending_dispatch', 'cat5_opens_hides_pending_after_deadline',
    'cat5_surface_dispatch_positive_control', 'cat5_closed_window_quiet_after_deadline',
    'cat5_dispatch_surface_safe',
)
TRACE_OWNERS = {'Overlap': 'Report', 'Dispatch': 'Observer'}
OVERLAP_TEST = 'crates/iptv-runtime/src/imports/recovery_tests.rs'
EXTRA_CLAIMS = {
    'Clock': ('cat3_guide_gate_iff', 'cat3_guide_rejects_either_future',
              'cat3_guide_allows_before_or_equal', 'cat3_guide_after_publication'),
    'Observer': NEGATIVE_CLAIMS + DISPATCH_CLAIMS,
    'Report': ('old_park_does_not_identify_new', 'old_receipt_does_not_identify_new',
               'both_receipts_observed', 'import_identity_safe',
               'cat8_skew_safe', 'cat8_skew_crosses', 'cat8_skew_finite_lead_fails'),
}
TABLES = {
    'Target': (['-', 'P', 'PC', 'PR', 'PCR'], ('012', '01', '01')),
    'Teardown': (['-', 'S', 'R'], ('12', '01', '01')),
    'Clock': (CLOCK_PATHS, ('012345', '01', '01', '01')),
    'Freshness': (['-', 'I', 'ID', 'IDI', 'IDID'], ('012', '012', '01', '01')),
    'Observer': (['-', 'O', 'OB', *NEGATIVE_PATHS], ('12', '12', '01')),
    'Dispatch': (['-', 'T', 'TLA', 'TLAQ', 'TL'], ('0123', '0123', '01')),
    'Release': (['HD', 'HT', 'HRP'], ('01', ('200', '503'))),
    'Socket': (['H', 'HP', 'HPP', 'HPPC', 'S', 'SA', 'SAA', 'SAAA', 'SAAAA', 'SAAAAA', 'SAAAAAT'],
               ('012345', '012', '01', '012')),
    'Report': (prefixes(trace_proofs.REPORT_EVENTS), ('01',) * 4),
    'Overlap': (['-', 'P', 'PN', 'PNR', 'PNRA', 'PNRAB', 'PNRABS', 'PNRABSC'], ('01',) * 4),
    'Space': (list(SPACE_INPUTS), (*zip(*SPACE_INPUTS.values()), ('60', '600', '3600'), '01')),
    'Image': (['-', 'D', 'DG', 'DGU', 'DGUR'], ('01', '01', '01', '012')),
    'Metadata': (['-', 'W', 'WD', 'WH'], (('0', '188'), ('0', '188'), '01', '01')),
    'Hooks': ([t for t in prefixes('ABXY') if t.count('A') <= 1 and t.count('B') <= 1], ('012', '012')),
}


def read_traces(project, module):
    expected, columns = TABLES[module]
    path = project / f'{module.lower()}-traces.tsv'
    missing = set(expected)
    rows = []
    for number, line in enumerate(path.read_text(encoding='ascii').splitlines(), 1):
        trace, *values = line.split('\t')
        domains = ('01', '012', '01') if module == 'Observer' and trace in NEGATIVE_PATHS else columns
        if (trace not in missing or len(values) != len(columns)
                or any(v not in tuple(domain) for v, domain in zip(values, domains))
                or (module == 'Space' and tuple(values[:2]) != SPACE_INPUTS[trace])):
            raise ValueError(f'{path}:{number}: invalid or duplicate {module.lower()} trace {line!r}')
        missing.remove(trace)
        rows.append((trace, *values))
    if missing:
        raise ValueError(f'missing {module.lower()} traces: {sorted(missing)}')
    if module in ORDERED and [row[0] for row in rows] != expected:
        raise ValueError(f'{path}: expected prefixes in order {expected}')
    return rows


def check_clock_audit(app, matrix):
    """Match direct environment tuples to their top-level Rust fixture or test."""
    owners = []
    for path in app.rglob('*.rs'):
        source = path.read_text()
        if 'IPTV_TEST_USE_ENGINE_WALL_CLOCK' not in source:
            continue
        code = mask_rust(source)
        for setting in re.finditer(r'\(\s*"IPTV_TEST_USE_ENGINE_WALL_CLOCK"\s*,', source):
            if code[setting.start()] != '(':  # comment or literal
                continue
            names = re.findall(r'^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)',
                               code[:setting.start()], re.M)
            owner = names[-1] if names else '<unknown>'
            owners.append(f'{path.relative_to(app).as_posix()}::{owner}')
    rows = re.findall(r'^\| `([\w/]+\.rs::\w+)` \| \S', matrix, re.M)
    if sorted(owners) != sorted(rows):
        raise ValueError(f'update the engine wall clock audit for {sorted(set(owners) ^ set(rows))} '
                         f'({len(owners)} settings, {len(rows)} rows)')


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
    if set(modules) | TRACE_OWNERS.keys() != set(TABLES):
        raise ValueError('register a shared trace table for every category')
    for number, module, bad, good, safety, path, test in CONTRACTS:
        text = (src / f'{module}.antt').read_text()
        extra = EXTRA_CLAIMS.get(module, ())
        for claim in (bad, good, safety, *extra):
            if not re.search(rf'^pub {claim}\s*:', text, re.M):
                raise ValueError(f'category {number} missing {module}.{claim}')
        source = (root / path).read_text()
        if not re.search(rf'^\s*(?:async )?(?:fn|def) {test}\(', source, re.M):
            raise ValueError(f'category {number} missing {path}::{test}')
        if f'contracts/stability/{module.lower()}-traces.tsv' not in source:
            raise ValueError(f'category {number} missing {module} replay input in {path}')
    playback = (root / APP / 'recordings_transport.rs').read_text()
    if (not re.search(r'^#\[test\]\s+fn negative_observer_replays_source_changes\(', playback, re.M)
            or 'contracts/stability/observer-traces.tsv' not in playback):
        raise ValueError('category 5 missing negative observer replay')
    browse = (root / DISPATCH_TEST).read_text()
    if (not re.search(r'^#\[test\]\s+fn a_closed_windows_browse_timer_does_not_tune_its_replacement\(', browse, re.M)
            or 'contracts/stability/dispatch-traces.tsv' not in browse):
        raise ValueError('category 5 missing per-surface dispatch replay')
    imports = (root / OVERLAP_TEST).read_text()
    if (not re.search(r'^#\[tokio::test\]\s+async fn overlapping_imports_require_their_own_receipts\(', imports, re.M)
            or 'contracts/stability/overlap-traces.tsv' not in imports):
        raise ValueError('category 8 missing overlapping import replay')
    tables = {module: read_traces(project, module) for module in TABLES}
    matrix = (project / 'README.md').read_text()
    check_clock_audit(root / APP, matrix)
    if '[5 rows](dispatch-traces.tsv)' not in matrix:
        raise ValueError('update coverage matrix evidence for surface dispatch')
    if '[8 rows](overlap-traces.tsv)' not in matrix:
        raise ValueError('update coverage matrix evidence for overlapping imports')
    for number, module, *_ in CONTRACTS:
        link = f'| {number} [{module}](src/{module}.antt) | [{len(tables[module])} rows]({module.lower()}-traces.tsv) |'
        if not any(line.startswith(link) and len(line.split('|')) == 6
                   and all(cell.strip() for cell in line.split('|')[3:5]) for line in matrix.splitlines()):
            raise ValueError(f'update coverage matrix evidence for category {number} ({module})')
    return tables


def prepare_project(root, tables, tmp):
    project = shutil.copytree(root / PROJECT, Path(tmp) / 'stability')
    for module, rows in tables.items():
        appendix = trace_proofs.render(module, rows)
        owner = TRACE_OWNERS.get(module, module)
        with (project / 'src' / f'{owner}.antt').open('a', encoding='utf-8') as target:
            target.write('\n' + appendix)
    return project


def check(project, timeout=300):
    # Mount the proof project alone. No network or writes during checking.
    return subprocess.run([
        'docker', 'run', '--rm', '--network=none', '--read-only', '--cap-drop=ALL',
        '--security-opt=no-new-privileges', '-v', f'{project}:/work:ro', '-w', '/work',
        IMAGE, 'antt', 'check', '--no-cache', 'src',
    ], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=timeout)


def verify(output):
    for number, module, _, _, safety, _, _ in CONTRACTS:
        if not re.search(rf'^src/{module}\.antt: [1-9]\d* declaration\(s\) admitted, 0 rejected, 0 with holes$', output, re.M):
            raise ValueError(f'no clean checker result for category {number} ({module})')
        print(f'{number:02} {module}: {safety} checked')
        for claim in EXTRA_CLAIMS.get(module, ()):
            print(f'{number:02} {module}: {claim} checked')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--inventory-only', action='store_true', help='check links without running AnTT')
    args = parser.parse_args()
    tables = inventory(ROOT)
    if not args.inventory_only:
        # Local definitions unfold in their own modules. Keep temporary proofs out of the source tree.
        with tempfile.TemporaryDirectory() as tmp:
            project = prepare_project(ROOT, tables, tmp)
            result = check(project)
        print(result.stdout, end='')
        result.check_returncode()
        verify(result.stdout)
        for module, rows in tables.items():
            print(f'{module}: {len(rows)} trace rows checked')


if __name__ == '__main__':
    main()
