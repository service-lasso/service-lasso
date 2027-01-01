"""Static guard for the external source-binding workflow, not native proof."""
from pathlib import Path
import unittest
from prior_reader import READERS

ROOT=Path(__file__).resolve().parents[3]
WORKFLOW=ROOT/'.github/workflows/retained-windows-fixture-create.yml'

class Workflow(unittest.TestCase):
    def test_fixed_sources_and_custody_gate_precede_any_fixture(self):
        text=WORKFLOW.read_text()
        for source in READERS:self.assertEqual(text.count('          - '+source),1)
        self.assertIn('ref: 422a0623f5d19770cecbb1a109f4c0eb5d287edb',text)
        self.assertIn('ref: ${{ matrix.reader }}',text)
        self.assertLess(text.index('windows_reader_job_control.py'),text.index('windows_reader_image_control.py'))
        self.assertLess(text.index('windows_reader_image_control.py'),text.index('windows_reader_fixture_build_control.py'))
        self.assertLess(text.index('windows_reader_fixture_build_control.py'),text.index('windows_reader_fixture_control.py'))
        self.assertLess(text.index('windows_reader_fixture_control.py'),text.index('windows_reader_fixture_attest.py'))
        self.assertNotIn('--inspect',text)
    def test_distinct_targets_and_post_comparison_rechecks(self):
        text=WORKFLOW.read_text()
        for name in ('rl5-current-target','rl5-current-build','rl5-prior-target','rl5-prior-build','rl5-cargo-home','rl5-generated'):
            self.assertEqual(text.count("'"+name+"'"),1)
        after=text.split('python -B study/rust/state/study/windows_reader_fixture_control.py --scratch',1)[1]
        self.assertIn('Get-FileHash -Algorithm SHA256 -LiteralPath $currentImage',after)
        self.assertIn('Get-FileHash -Algorithm SHA256 -LiteralPath $priorImage',after)
        self.assertIn('git -C $tree rev-parse HEAD',after)
        self.assertIn('git -C $tree status --porcelain --untracked-files=all',after)
        self.assertLess(after.index('git -C $tree status --porcelain'),after.index('python -B study/rust/state/study/windows_reader_fixture_attest.py'))

if __name__=='__main__':unittest.main()
