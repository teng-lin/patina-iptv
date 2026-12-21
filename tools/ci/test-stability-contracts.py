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
        for path in {'docs/test-stability.md', *(row[-2] for row in contracts.CONTRACTS)}:
            dest = self.root / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(contracts.ROOT / path, dest)

    def test_current_inventory(self):
        contracts.inventory(self.root)

    def test_report_traces_cover_every_prefix_once(self):
        path = self.project / 'report-traces.tsv'
        lines = path.read_text().splitlines()
        for change in (lines[1:], lines[:-1] + [lines[0]], [lines[0] + '0', *lines[1:]]):
            path.write_text('\n'.join(change))
            with self.assertRaisesRegex(ValueError, 'report trace'):
                contracts.inventory(self.root)

    def test_new_category_needs_a_contract(self):
        guide = self.root / 'docs/test-stability.md'
        heading = '## Recurring Flake Categories\n'
        guide.write_text(guide.read_text().replace(heading, heading + '### 99. New category\n'))
        with self.assertRaisesRegex(ValueError, 'guide categories'):
            contracts.inventory(self.root)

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
