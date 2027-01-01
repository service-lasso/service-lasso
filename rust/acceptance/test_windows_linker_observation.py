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


    def test_image_detail_is_closed_and_bound_to_primary(self):
        expected={0:'no-error',5:'access-denied',6:'invalid-handle',87:'invalid-parameter',299:'partial-copy',1234:'other'}
        for code, category in expected.items():
            self.assertEqual(diagnostic.image_category(code),category)
        primary=diagnostic.make('win32-arm64','a'*40,'123','1',RESULT,'member-image')
        for state in diagnostic.IMAGE_STATES:
            for category in diagnostic.IMAGE_ERRORS:
                row=diagnostic.make_image_detail(primary,state,category)
                with tempfile.TemporaryDirectory() as root:
                    diagnostic.write_image_detail(Path(root)/'image.json',row)
        for state, category in (('exited','other'),('live','C:/private')):
            with self.assertRaises(ValueError): diagnostic.make_image_detail(primary,state,category)
        altered=dict(primary,stage='member-check')
        with self.assertRaises(ValueError): diagnostic.make_image_detail(altered,'live','other')
        altered=dict(primary,runId='private')
        with self.assertRaises(ValueError): diagnostic.make_image_detail(altered,'live','other')


if __name__ == '__main__': unittest.main()
