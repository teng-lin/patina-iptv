#!/usr/bin/env python3
"""Verify and stage the exact approved alpha.1 release run for manifest-only recovery."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
import zipfile

REPO = 'teng-lin/patina-iptv'
TAG = 'v0.3.0-alpha.1'
SHA = 'fa5b9bc45ce87a12c48746282e94f02613bece73'
RUN = 51117011271
ATTEMPT = 11
TESTED_SHA = '0837de7237b03263e55cf7524894ded6cb18a1a0'
TESTED_RUN = 51089684843
ARTIFACTS = json.loads(Path(__file__).with_name('alpha-recovery-artifacts.json').read_text())
SEAL_KEYS = {name for name in ARTIFACTS if name.startswith('signing-input-') or name.startswith('packages-') and name not in {
    'packages-android', 'packages-macos', 'packages-windows', 'packages-candidate-evidence'}}
SUCCESS = {
    'plan', 'package / package (macos, macos-15)', 'package / package (linux, ubuntu-24.04)',
    'package / windows-package', 'package / sbom', 'package / android-native (arm64-v8a)',
    'package / android-native (armeabi-v7a)', 'package / android-package', 'alpha-seal',
    'sign (macos, macos-15)', 'sign (android, ubuntu-24.04)', 'windows-sign', 'verify-windows', 'manifest',
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def api(path):
    return json.loads(subprocess.check_output(['gh', 'api', f'repos/{REPO}/{path}']))


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def check_context(env):
    require(env.get('GITHUB_REPOSITORY') == REPO and env.get('GITHUB_EVENT_NAME') == 'workflow_dispatch'
            and env.get('GITHUB_REF') == 'refs/heads/master', 'recovery requires the repository master dispatch')
    require(env.get('ALPHA_RELEASE_SHA') == SHA, 'the exact alpha approval is required')
    require(re.fullmatch(r'[a-f0-9]{40}', env.get('GITHUB_SHA', '')), 'missing publisher commit')


def check_gate(env=os.environ, client=api):
    check_context(env)
    tag = client(f'git/ref/tags/{TAG}')['object']
    require(tag.get('type') == 'commit' and tag.get('sha') == SHA, 'approved alpha tag changed')
    comparison = client(f'compare/{SHA}...develop%2F0.3.0')
    require(comparison['merge_base_commit']['sha'] == SHA and comparison['status'] in {'ahead', 'identical'},
            'approved alpha is no longer in development history')
    run = client(f'actions/runs/{RUN}')
    require((run['id'], run['run_attempt'], run['event'], run['head_sha'], run['head_branch'],
             run['path'], run['status'], run['conclusion'], run['head_repository']['full_name']) ==
            (RUN, ATTEMPT, 'push', SHA, TAG, '.github/workflows/release.yml', 'completed', 'failure', REPO),
            'original release run identity changed')
    jobs = client(f'actions/runs/{RUN}/attempts/{ATTEMPT}/jobs?per_page=100')
    require(jobs['total_count'] == len(jobs['jobs']), 'incomplete original job inventory')
    conclusions = {job['name']: job['conclusion'] for job in jobs['jobs']}
    require(len(conclusions) == len(jobs['jobs']) and all(conclusions.get(name) == 'success' for name in SUCCESS),
            'original package or signing evidence is incomplete')
    require({name for name, result in conclusions.items() if result == 'failure'} == {'sign-manifest'}
            and all(result in {'success', 'skipped', 'failure'} for result in conclusions.values())
            and conclusions.get('publish') == conclusions.get('verify-published') == 'skipped',
            'original release did not stop at manifest signing')
    tested = client(f'actions/runs/{TESTED_RUN}')
    require(tested['head_sha'] == TESTED_SHA and tested['conclusion'] == 'success'
            and tested['event'] == 'pull_request' and tested['path'] == '.github/workflows/validation.yml'
            and tested['head_repository']['full_name'] == REPO, 'approved PR validation evidence changed')


def check_inventory(response):
    require(response['total_count'] == len(response['artifacts']), 'incomplete original artifact inventory')
    names = {item['name']: item for item in response['artifacts']}
    require(len(names) == len(response['artifacts']), 'duplicate original artifact names')
    for name, expected in ARTIFACTS.items():
        actual = names.get(name, {})
        origin = actual.get('workflow_run', {})
        require(actual.get('id') == expected['id'] and actual.get('digest') == expected['digest']
                and not actual.get('expired', True) and origin.get('id') == RUN and origin.get('head_sha') == SHA,
                f'original artifact changed or expired: {name}')


def unpack(archive, destination):
    with zipfile.ZipFile(archive) as bundle:
        for entry in bundle.infolist():
            name = entry.filename
            require(not entry.is_dir() and re.fullmatch(r'[A-Za-z0-9_.-]+', name)
                    and name not in {'.', '..'} and stat.S_IFMT(entry.external_attr >> 16) in {0, stat.S_IFREG},
                    f'unexpected artifact member: {name!r}')
            with bundle.open(entry) as source, (destination / name).open('xb') as target:
                shutil.copyfileobj(source, target)


def file_inventory(root):
    return {str(path.relative_to(root)): digest(path) for path in sorted(root.rglob('*')) if path.is_file()
            and path != root / 'inventory.json'}


def check_staged(root):
    expected = json.loads((root / 'inventory.json').read_text())
    require(file_inventory(root) == expected, 'staged recovery bytes changed')


def check_source(source):
    head = subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip()
    require(head == SHA, 'recovery tools must come from the approved tag')


def stage(source, root):
    check_gate()
    check_source(source)
    check_inventory(api(f'actions/runs/{RUN}/artifacts?per_page=100'))
    root.mkdir()
    for group in ('dist', 'manifest', 'signing-status', 'changelog'):
        (root / group).mkdir()
    with tempfile.TemporaryDirectory() as temporary:
        archive = Path(temporary) / 'artifact.zip'
        for name, record in ARTIFACTS.items():
            if name.startswith('signing-input-'):
                continue  # These unsigned inputs were sealed; never re-sign platform packages.
            destination = root / ('dist' if name.startswith('packages-') else 'signing-status'
                                  if name.startswith('signing-status-') else 'manifest'
                                  if name == 'update-manifest' else 'changelog')
            with archive.open('wb') as stream:
                subprocess.run(['gh', 'api', f'repos/{REPO}/actions/artifacts/{record["id"]}/zip'],
                               stdout=stream, check=True)
            require('sha256:' + digest(archive) == record['digest'], f'artifact ZIP changed: {name}')
            unpack(archive, destination)
    seal_path = root / 'dist/candidate-manifest.json'
    seal = json.loads(seal_path.read_text())
    require((seal['schema'], seal['sha'], seal['tag'], seal['repository'], seal['run_id'], seal['attempt'],
             seal['pr_validation'], seal['tested_head'], seal['full_validation']) ==
            ('alpha-package-seal-v1', SHA, TAG, REPO, RUN, 9, TESTED_RUN, TESTED_SHA, 'skipped'),
            'original alpha seal identity changed')
    require(seal['artifacts'] == {name: ARTIFACTS[name] for name in SEAL_KEYS}, 'alpha seal inventory changed')
    for name, expected in seal['inputs'].items():
        require(digest(source / name) == expected, f'approved recipe changed: {name}')
    require(all(json.loads((root / f'signing-status/{platform}.json').read_text()) ==
                {'platform': platform, 'signed': False} for platform in ('macos', 'windows')),
            'original desktop preview policy changed')
    # Recompute the original manifest with its original release date and checked notes.
    with tempfile.TemporaryDirectory() as temporary:
        checked = Path(temporary) / 'manifest'
        subprocess.run(['python3', str(source / 'tools/ci/sign-update-manifest.py'), 'stage',
                        str(root / 'dist'), TAG, str(root / 'signing-status'), str(root / 'changelog/CHANGELOG.md'),
                        str(checked), '--repository', REPO, '--commit', SHA, '--released', '2026-12-22'], check=True)
        require((checked / 'update.json').read_bytes() == (root / 'manifest/update.json').read_bytes(),
                'staged manifest does not describe original packages and notes')
    # Keep the exact seal alongside the publisher identity expected by public verification.
    shutil.copyfile(seal_path, root / 'dist/alpha-package-seal.json')
    seal['publisher'] = {'sha': os.environ['GITHUB_SHA'], 'ref': os.environ['GITHUB_REF']}
    seal['original_seal_sha256'] = digest(seal_path)
    seal_path.write_text(json.dumps(seal, indent=2, sort_keys=True) + '\n')
    (root / 'inventory.json').write_text(json.dumps(file_inventory(root), sort_keys=True) + '\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['stage', 'check', 'gate'])
    parser.add_argument('source', type=Path)
    parser.add_argument('root', type=Path)
    args = parser.parse_args()
    if args.action == 'stage':
        stage(args.source, args.root)
    else:
        check_gate()
        check_source(args.source)
        if args.action == 'check':
            check_staged(args.root)


if __name__ == '__main__':
    main()
