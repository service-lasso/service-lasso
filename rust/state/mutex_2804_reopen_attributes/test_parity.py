import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_only_reopen_access_changed(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804_reopen_diagnostic.rs').read_text()
        actual = (tests / 'windows_mutex_2804_reopen_attributes.rs').read_text()
        old = '''Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS'''
        new = '''Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{
            FILE_READ_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS'''
        self.assertEqual(original.count(old), 1)
        self.assertEqual(original.count('            GENERIC_READ,\n            FILE_SHARE_READ | FILE_SHARE_WRITE,'), 1)
        expected = original.replace(old, new).replace('            GENERIC_READ,\n            FILE_SHARE_READ | FILE_SHARE_WRITE,', '            FILE_READ_ATTRIBUTES,\n            FILE_SHARE_READ | FILE_SHARE_WRITE,')
        self.assertEqual(actual, expected)


if __name__ == '__main__': unittest.main()
