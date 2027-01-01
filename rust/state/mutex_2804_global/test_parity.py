import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_only_mutex_namespace_changed(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804_named.rs').read_text()
        actual = (tests / 'windows_mutex_2804_global.rs').read_text()
        self.assertEqual(original.count('Local\\\\ServiceLasso2804Test-'), 1)
        self.assertEqual(actual, original.replace('Local\\\\ServiceLasso2804Test-', 'Global\\\\ServiceLasso2804Test-'))


if __name__ == '__main__': unittest.main()
