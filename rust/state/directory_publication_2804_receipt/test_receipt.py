import unittest
from receipt import project

CASE=b'test generated_nonempty_directory_publication ... \n'
MARKER=b'DIRECTORY_PUBLICATION=observed;interruption=unavailable;fixture=retained\n'
SUMMARY=b'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n'

class Receipt(unittest.TestCase):
    def test_fixed_single_success(self):
        good=CASE+MARKER+b'ok\n'+SUMMARY
        value=project(good,0,'windows-arm64')
        self.assertEqual((value['outcome'],value['interruption'],value['fixture']),('observed','unavailable','retained'))
        for raw,code in ((good,1),(CASE+SUMMARY,0),(good+good,0),(good.replace(b'0 filtered',b'1 filtered'),0)):
            self.assertEqual(project(raw,code,'windows-arm64')['outcome'],'unavailable')

if __name__ == '__main__': unittest.main()
