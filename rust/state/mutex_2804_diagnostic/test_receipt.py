import unittest
from receipt import project


class ReceiptTests(unittest.TestCase):
    def test_expected_libtest_formats(self):
        for line in (b'MUTEX_2804=observed\n', b'test mutex_control::generated_mutex_mechanics ... MUTEX_2804=observed\r\n'):
            self.assertEqual(project(line, 0, 'windows-x64')['outcome'], 'observed')

    def test_refuses_failure_duplicates_and_spoof(self):
        marker = b'MUTEX_2804=observed\n'
        for raw, status in ((marker, 1), (marker + marker, 0), (b'spoof ' + marker, 0), (b'', 0)):
            self.assertEqual(project(raw, status, 'windows-arm64')['outcome'], 'unavailable')

    def test_refuses_oversized(self):
        self.assertEqual(project(b'x' * (4 * 1024 * 1024 + 1), 0, 'windows-x64')['outcome'], 'unavailable')


if __name__ == '__main__':
    unittest.main()
