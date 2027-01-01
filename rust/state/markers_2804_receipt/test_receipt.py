import unittest
from receipt import project

CASE = b'test generated_read_only_marker_baseline ... ok\n'
SUMMARY = b'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n'

class Receipt(unittest.TestCase):
    def test_only_single_success(self):
        result = project(CASE + SUMMARY, 0, 'windows-arm64')
        self.assertEqual(result['outcome'], 'observed-subset')
        self.assertEqual((result['redirected'],result['unreadable']),('unavailable','unavailable'))
        for raw, status in ((CASE + SUMMARY,1),(SUMMARY,0),(CASE,0),(CASE + CASE + SUMMARY,0),(CASE + SUMMARY + SUMMARY,0)):
            self.assertEqual(project(raw,status,'windows-arm64')['outcome'],'unavailable')

if __name__ == '__main__': unittest.main()
