import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_only_inherited_handle_and_file_negative_change(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804_diagnostic.rs').read_text()
        actual = (tests / 'windows_mutex_2804_inherited.rs').read_text()
        start = '#[cfg(windows)]\nfn inherited('
        end = '\nfn spawn('
        original = original[:original.index(start)] + original[original.index(end, original.index(start)):]
        actual = actual[:actual.index(start)] + actual[actual.index(end, actual.index(start)):]
        negative = '''        if identity(&File::open(&entry)?).is_ok() {
            return Err(fail("inherited-file"));
        }
'''
        self.assertEqual(actual.count(negative), 1)
        self.assertEqual(actual.replace(negative, ''), original)


if __name__ == '__main__': unittest.main()
