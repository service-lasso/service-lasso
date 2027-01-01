import unittest
from pathlib import Path

class Parity(unittest.TestCase):
    def test_original_baseline_preserved(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'read_only_markers_2804.rs').read_text()
        actual = (tests / 'read_only_redirect_2804.rs').read_text()
        self.assertTrue(actual.startswith(original + '\n#[cfg(windows)]\n#[test]\nfn generated_windows_redirect_control()'))

if __name__ == '__main__': unittest.main()
