#!/usr/bin/env python3
"""The one-shot recovery rejects different source, run, artifacts and staged bytes."""
import copy
import json
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

recovery = runpy.run_path(str(Path(__file__).with_name('recover-alpha.py')))
SHA = recovery['SHA']
REPO = recovery['REPO']
RUN = recovery['RUN']
ARTIFACTS = recovery['ARTIFACTS']


class Recovery(unittest.TestCase):
    def setUp(self):
        self.env = {'GITHUB_REPOSITORY': REPO, 'GITHUB_EVENT_NAME': 'workflow_dispatch',
                    'GITHUB_REF': 'refs/heads/master', 'GITHUB_SHA': '1' * 40, 'ALPHA_RELEASE_SHA': SHA}
        self.responses = {
            f'git/ref/tags/{recovery["TAG"]}': {'object': {'type': 'commit', 'sha': SHA}},
            f'compare/{SHA}...develop%2F0.3.0': {'merge_base_commit': {'sha': SHA}, 'status': 'ahead'},
            f'actions/runs/{RUN}': {'id': RUN, 'run_attempt': 11, 'event': 'push', 'head_sha': SHA,
                                   'head_branch': recovery['TAG'], 'path': '.github/workflows/release.yml',
                                   'status': 'completed', 'conclusion': 'failure', 'head_repository': {'full_name': REPO}},
            f'actions/runs/{recovery["TESTED_RUN"]}': {'head_sha': recovery['TESTED_SHA'], 'event': 'pull_request',
                'path': '.github/workflows/validation.yml', 'conclusion': 'success', 'head_repository': {'full_name': REPO}},
        }
        jobs = [{'name': name, 'conclusion': 'success'} for name in recovery['SUCCESS']]
        jobs += [{'name': 'sign-manifest', 'conclusion': 'failure'}, {'name': 'publish', 'conclusion': 'skipped'},
                 {'name': 'verify-published', 'conclusion': 'skipped'}]
        self.job_key = f'actions/runs/{RUN}/attempts/11/jobs?per_page=100'
        self.responses[self.job_key] = {'total_count': len(jobs), 'jobs': jobs}
        self.artifacts = [{'name': name, **record, 'expired': False,
                           'workflow_run': {'id': RUN, 'head_sha': SHA}} for name, record in ARTIFACTS.items()]

    def gate(self):
        recovery['check_gate'](self.env, self.responses.__getitem__)

    def test_gate_accepts_only_approved_original_tag_and_master_dispatch(self):
        self.gate()
        for name, value in [('GITHUB_REPOSITORY', 'example/fork'), ('GITHUB_EVENT_NAME', 'push'),
                            ('GITHUB_REF', 'refs/heads/develop/0.3.0'), ('ALPHA_RELEASE_SHA', '2' * 40)]:
            with self.subTest(name=name):
                original = self.env[name]
                self.env[name] = value
                with self.assertRaises(ValueError):
                    self.gate()
                self.env[name] = original
        original = copy.deepcopy(self.responses)
        for key, change in [(f'git/ref/tags/{recovery["TAG"]}', {'object': {'type': 'commit', 'sha': '2' * 40}}),
                            (f'compare/{SHA}...develop%2F0.3.0', {'status': 'diverged'}),
                            (f'actions/runs/{RUN}', {'run_attempt': 12}),
                            (f'actions/runs/{recovery["TESTED_RUN"]}', {'conclusion': 'failure'})]:
            with self.subTest(key=key):
                self.responses[key].update(change)
                with self.assertRaises(ValueError):
                    self.gate()
                self.responses = copy.deepcopy(original)

    def test_gate_rejects_failed_or_missing_package_and_completed_publication(self):
        jobs = self.responses[self.job_key]['jobs']
        for name, result in [('sign (macos, macos-15)', 'cancelled'), ('manifest', 'failure'), ('publish', 'success')]:
            job = next(job for job in jobs if job['name'] == name)
            original = job['conclusion']
            job['conclusion'] = result
            with self.assertRaises(ValueError):
                self.gate()
            job['conclusion'] = original
        jobs.pop()
        with self.assertRaises(ValueError):
            self.gate()

    def test_artifact_inventory_rejects_expired_wrong_or_duplicate_inputs(self):
        response = {'total_count': len(self.artifacts), 'artifacts': self.artifacts}
        recovery['check_inventory'](response)
        for key, value in [('id', 7), ('digest', 'sha256:' + '0' * 64), ('expired', True),
                           ('workflow_run', {'id': RUN, 'head_sha': '0' * 40})]:
            different = copy.deepcopy(response)
            different['artifacts'][0][key] = value
            with self.assertRaises(ValueError):
                recovery['check_inventory'](different)
        different = copy.deepcopy(response)
        different['artifacts'].append(different['artifacts'][0])
        different['total_count'] += 1
        with self.assertRaises(ValueError):
            recovery['check_inventory'](different)

    def test_zip_and_staged_files_fail_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / 'input.zip'
            destination = root / 'stage'
            destination.mkdir()
            with zipfile.ZipFile(archive, 'w') as bundle:
                bundle.writestr('payload', 'immutable')
            recovery['unpack'](archive, destination)
            inventory = destination / 'inventory.json'
            inventory.write_text(json.dumps(recovery['file_inventory'](destination)))
            recovery['check_staged'](destination)
            (destination / 'payload').write_text('changed')
            with self.assertRaises(ValueError):
                recovery['check_staged'](destination)
            with zipfile.ZipFile(archive, 'w') as bundle:
                bundle.writestr('../outside', 'escape')
            with self.assertRaises(ValueError):
                recovery['unpack'](archive, destination)
            self.assertFalse((root / 'outside').exists())


if __name__ == '__main__':
    unittest.main()
