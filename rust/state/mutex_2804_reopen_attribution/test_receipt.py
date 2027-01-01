import unittest
from receipt import child, project


class ReceiptTests(unittest.TestCase):
    def test_error_and_success(self):
        stage = ''.join('MUTEX_STAGE=' + x + '\n' for x in child.parent.STAGES[:7])
        events = ''.join('MUTEX_CHILD=' + x + '\n' for x in child.EVENTS[:9])
        for category in ('error-5', 'error-6', 'error-32', 'error-87', 'other'):
            raw = (stage + events + 'MUTEX_REOPEN=' + category + '\n').encode()
            self.assertEqual(project(raw, 0, 1, 'windows-arm64')['reopen'], category)
            self.assertEqual(project(raw + b'MUTEX_REOPEN=success\n', 0, 1, 'windows-arm64')['reopen'], 'unavailable')
        raw = (stage + events + 'MUTEX_REOPEN=success\nMUTEX_CHILD=child-directory-recheck\n').encode()
        self.assertEqual(project(raw, 0, 1, 'windows-arm64')['reopen'], 'success')
        self.assertEqual(project(raw.replace(b'MUTEX_CHILD=child-directory-recheck\n', b''), 0, 1, 'windows-arm64')['reopen'], 'unavailable')


if __name__ == '__main__': unittest.main()
