"""Ensure attribution adds fixed events without changing the build helper."""
import ast
from pathlib import Path
import unittest

HERE = Path(__file__).resolve().parent

class Parity(unittest.TestCase):
    def test_only_fixed_markers_were_added(self):
        base = (HERE / 'windows_reader_fixture_build.py').read_text()
        observed = (HERE / 'windows_reader_fixture_build_instrumented.py').read_text()
        markers = [line for line in observed.splitlines() if line.strip().startswith('mark(')]
        self.assertEqual([line.strip() for line in markers], [
            'mark("config-enter")', 'mark("config-done")',
            'mark("image-enter")', 'mark("image-done")',
            'mark("spawn-enter")', 'mark("spawn-done")',
            'mark("wait-enter")', 'mark("wait-done")',
            'mark("job-empty-enter")', 'mark("job-empty-done")',
            'mark("settlement-enter")', 'mark("settlement-done")',
            'mark("image-close-enter")', 'mark("image-close-done")'])
        without = ''.join(line for line in observed.splitlines(keepends=True)
                          if not line.strip().startswith('mark('))
        self.assertEqual(without, base)
        ast.parse(observed)

if __name__ == '__main__':
    unittest.main()
