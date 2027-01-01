import tempfile
from pathlib import Path
import unittest
import windows_linker_observation as diagnostic


RESULT={'failure':'observation','host':'win32-arm64','testSourceRevision':'a'*40,'runId':'123','runAttempt':'1'}


class ClosedAttribution(unittest.TestCase):
    def test_fixed_categories_and_observation_binding(self):
        for stage in diagnostic.STAGES:
            row=diagnostic.make('win32-arm64','a'*40,'123','1',RESULT,stage)
            with tempfile.TemporaryDirectory() as root:
                diagnostic.write(Path(root)/'receipt.json',row)
        for stage in ('C:/private','other',''):
            with self.assertRaises(ValueError):
                diagnostic.make('win32-arm64','a'*40,'123','1',RESULT,stage)
        with self.assertRaises(ValueError):
            diagnostic.make('win32-arm64','a'*40,'123','1',dict(RESULT,failure='natural-timeout'),'member-image')
        for field in ('host','testSourceRevision','runId','runAttempt'):
            with self.assertRaises(ValueError):
                diagnostic.make('win32-arm64','a'*40,'123','1',dict(RESULT,**{field:'other'}),'member-image')


if __name__ == '__main__': unittest.main()
