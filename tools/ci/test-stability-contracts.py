"""Guard the links between guide categories, checked proofs and companion tests."""
import importlib.util
from pathlib import Path
import shutil
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("contracts", Path(__file__).with_name("stability-contracts.py"))
contracts = importlib.util.module_from_spec(spec)
spec.loader.exec_module(contracts)


class Contracts(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.project = self.root / contracts.PROJECT
        shutil.copytree(contracts.ROOT / contracts.PROJECT, self.project)
        for path in {'docs/test-stability.md', contracts.APP + 'recordings_transport.rs', contracts.OVERLAP_TEST, contracts.DISPATCH_TEST, *(row[-2] for row in contracts.CONTRACTS)}:
            dest = self.root / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(contracts.ROOT / path, dest)

        for path in (contracts.ROOT / contracts.APP).rglob('*.rs'):
            if 'IPTV_TEST_USE_ENGINE_WALL_CLOCK' in path.read_text():
                dest = self.root / path.relative_to(contracts.ROOT)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, dest)

    def test_new_clock_owner_needs_review(self):
        source = self.root / contracts.APP / 'new_clock.rs'
        setting = '("IPTV_TEST_USE_ENGINE_WALL_CLOCK", "1")'
        source.write_text(f'// {setting}\n')
        contracts.inventory(self.root)
        source.write_text(f'fn example() {{ let env = {setting}; }}\n')
        with self.assertRaisesRegex(ValueError, 'new_clock.rs::example'):
            contracts.inventory(self.root)

    def test_current_inventory(self):
        sizes = {name: len(rows) for name, rows in contracts.inventory(self.root).items()}
        self.assertEqual(sizes, {
            'Target': 5, 'Teardown': 3, 'Clock': 15, 'Freshness': 5,
            'Observer': 21, 'Dispatch': 5, 'Release': 3, 'Socket': 11, 'Report': 121, 'Overlap': 8,
            'Space': 8, 'Image': 5, 'Metadata': 4, 'Hooks': 191,
        })

    def test_each_table_needs_every_prefix_once_and_valid_values(self):
        for module in contracts.TABLES:
            path = self.project / f'{module.lower()}-traces.tsv'
            lines = path.read_text().splitlines()
            for change in (lines[1:], lines[:-1] + [lines[0]], [lines[0] + '0', *lines[1:]],
                           [lines[0][:-1] + '9', *lines[1:]]):
                with self.subTest(module=module, first=change[0], last=change[-1]):
                    path.write_text('\n'.join(change))
                    with self.assertRaisesRegex(ValueError, 'trace'):
                        contracts.read_traces(self.project, module)

    def test_space_inputs_preserve_exact_fit_and_shortfall(self):
        path = self.project / 'space-traces.tsv'
        path.write_text(path.read_text().replace('C\t599', 'C\t600'))
        with self.assertRaisesRegex(ValueError, 'invalid or duplicate space trace'):
            contracts.read_traces(self.project, 'Space')

    def test_multidigit_columns_require_complete_tokens(self):
        path = self.project / 'release-traces.tsv'
        path.write_text(path.read_text().replace('503', '50'))
        with self.assertRaisesRegex(ValueError, 'invalid or duplicate release trace'):
            contracts.read_traces(self.project, 'Release')

    def test_stale_coverage_matrix(self):
        path = self.project / 'README.md'
        path.write_text(path.read_text().replace('[11 rows](socket-traces.tsv)', '[10 rows](socket-traces.tsv)'))
        with self.assertRaisesRegex(ValueError, 'coverage matrix evidence for category 7'):
            contracts.inventory(self.root)

    def test_one_proof_per_row(self):
        for module, rows in contracts.inventory(self.root).items():
            appendix = contracts.trace_proofs.render(module, rows)
            proofs = [line for line in appendix.splitlines() if line.startswith('pub trace_')]
            self.assertEqual(len(proofs), len(rows), module)

    def test_missing_replay_input(self):
        path = self.root / contracts.APP / 'recorded.rs'
        path.write_text(path.read_text().replace('observer-traces.tsv', 'unrelated.tsv'))
        with self.assertRaisesRegex(ValueError, 'category 5 missing Observer replay input'):
            contracts.inventory(self.root)

    def test_negative_observer_requires_both_counterexamples_control_and_safety(self):
        path = self.project / 'src/Observer.antt'
        original = path.read_text()
        for name in ('cat5_finished_before_delivery', 'cat5_restored_snapshot',
                     'cat5_unchanged_accepted', 'cat5_negative_safe'):
            with self.subTest(name=name):
                path.write_text(original.replace(f'pub {name}', f'-- pub {name}'))
                with self.assertRaisesRegex(ValueError, f'Observer.{name}'):
                    contracts.inventory(self.root)

    def test_negative_observer_requires_an_executable_replay(self):
        path = self.root / contracts.APP / 'recordings_transport.rs'
        source = path.read_text()
        for removed in ('#[test]', 'observer-traces.tsv'):
            with self.subTest(removed=removed):
                path.write_text(source.replace(removed, ''))
                with self.assertRaisesRegex(ValueError, 'missing negative observer replay'):
                    contracts.inventory(self.root)

    def test_observer_prefixes_have_distinct_column_domains(self):
        path = self.project / 'observer-traces.tsv'
        original = path.read_text()
        for old, new in [('OB\t2\t2', 'OB\t2\t0'), ('NCRFD\t1\t2', 'NCRFD\t2\t2')]:
            with self.subTest(old=old):
                path.write_text(original.replace(old, new))
                with self.assertRaisesRegex(ValueError, 'invalid or duplicate observer trace'):
                    contracts.inventory(self.root)

    def test_sequential_replays_must_be_in_order(self):
        for module in contracts.ORDERED:
            path = self.project / f'{module.lower()}-traces.tsv'
            path.write_text('\n'.join(reversed(path.read_text().splitlines())))
            with self.assertRaisesRegex(ValueError, 'prefixes in order'):
                contracts.read_traces(self.project, module)

    def test_new_category_needs_a_contract(self):
        guide = self.root / 'docs/test-stability.md'
        heading = '## Recurring Flake Categories\n'
        guide.write_text(guide.read_text().replace(heading, heading + '### 99. New category\n'))
        with self.assertRaisesRegex(ValueError, 'guide categories'):
            contracts.inventory(self.root)

    def test_dispatch_requires_surface_proof_and_replay(self):
        checks = [(self.project / 'src/Observer.antt', name, f'Observer.{name}')
                  for name in contracts.DISPATCH_CLAIMS]
        checks.append((self.root / contracts.DISPATCH_TEST, 'dispatch-traces.tsv', 'missing per-surface'))
        for path, marker, error in checks:
            with self.subTest(marker=marker):
                original = path.read_text()
                path.write_text(original.replace(marker, 'removed'))
                with self.assertRaisesRegex(ValueError, error):
                    contracts.inventory(self.root)
                path.write_text(original)

    def test_overlap_needs_identity_proof_and_real_receivers(self):
        for filename, marker, error in (
            (self.project / 'src/Report.antt', 'pub import_identity_safe', 'Report.import_identity_safe'),
            (self.root / contracts.OVERLAP_TEST, 'overlap-traces.tsv', 'missing overlapping import replay'),
        ):
            with self.subTest(marker=marker):
                original = filename.read_text()
                filename.write_text(original.replace(marker, 'removed'))
                with self.assertRaisesRegex(ValueError, error):
                    contracts.inventory(self.root)
                filename.write_text(original)

    def test_dropped_module(self):
        root = self.project / 'src/Lib.antt'
        root.write_text(root.read_text().replace('pub mod Report', ''))
        with self.assertRaisesRegex(ValueError, 'register every'):
            contracts.inventory(self.root)

    def test_dropped_witness(self):
        path = self.project / 'src/Report.antt'
        path.write_text(path.read_text().replace('pub rearm_control', '-- pub rearm_control'))
        with self.assertRaisesRegex(ValueError, 'Report.rearm_control'):
            contracts.inventory(self.root)

    def test_removed_companion(self):
        (self.root / contracts.CONTRACTS[0][-2]).write_text('')
        with self.assertRaisesRegex(ValueError, 'category 1 missing'):
            contracts.inventory(self.root)

    def test_incomplete_checker_output(self):
        for output in ('', 'src/Target.antt: 0 declaration(s) admitted, 0 rejected, 0 with holes',
                       'src/Target.antt: 3 declaration(s) admitted, 0 rejected, 1 with holes'):
            with self.assertRaisesRegex(ValueError, 'category 1 '):
                contracts.verify(output)


if __name__ == '__main__':
    unittest.main()
