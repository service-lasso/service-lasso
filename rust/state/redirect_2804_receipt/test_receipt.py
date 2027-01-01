import unittest
from receipt import project

SUMMARY = b'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.01s\n'
CASE = b'test generated_windows_redirect_control ... \n'

class Receipt(unittest.TestCase):
    def test_fail_closed(self):
        good = CASE + b'WINDOWS_REDIRECT=observed\nok\n' + SUMMARY
        self.assertEqual(project(good,0,'windows-arm64')['outcome'],'observed')
        for raw, code in ((good,1), (good.replace(b'=observed',b'=unavailable'),0), (good+good,0), (SUMMARY,0), (good.replace(b"1 filtered out",b"0 filtered out"),0)):
            self.assertEqual(project(raw,code,'windows-arm64')['outcome'],'unavailable')

if __name__ == '__main__': unittest.main()
