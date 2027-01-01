from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import windows_reader_x64_build_copy as control

ARGS=('/source','/scratch/target','/scratch/build','/cargo','a'*64,'/scratch/home','/scratch')
class Job:
    def abort(self,*_):pass

class X64BuildCopy(unittest.TestCase):
    def test_build_then_copy_and_restore_without_source_claim(self):
        events=[];original_job=lambda *a,**k:Job();helper=SimpleNamespace(OwnedJob=original_job)
        def build(*_):events.append('build');helper.OwnedJob();return Path(ARGS[1])/'debug/state-fixture.exe'
        helper.build=build
        def copied(*_):events.append('copy');return ('multiple','b'*64)
        with patch.object(control.copy,'copy_output',side_effect=copied):
            result=control.run(helper,ARGS,None,None,None,None,'AMD64')
        self.assertEqual(events,['build','copy']);self.assertIs(helper.OwnedJob,original_job)
        self.assertEqual(result['sourceBinding'],'unverified');self.assertEqual(result['processTreeExit'],'verified')
        self.assertTrue(control.valid(result))

    def test_failed_build_forced_abort_wrong_path_host_and_copy_refuse(self):
        for mode in ('build','forced','path','host','copy'):
            events=[];original_job=lambda *a,**k:Job();helper=SimpleNamespace(OwnedJob=original_job)
            def build(*_):
                events.append('build')
                if mode=='build':raise ValueError('private')
                if mode=='forced':helper.OwnedJob().abort([])
                return Path('/wrong') if mode=='path' else Path(ARGS[1])/'debug/state-fixture.exe'
            helper.build=build
            def copied(*_):
                events.append('copy')
                if mode=='copy':raise ValueError('private')
                return ('one','b'*64)
            with self.subTest(mode=mode),patch.object(control.copy,'copy_output',side_effect=copied):
                result=control.run(helper,ARGS,None,None,None,None,'arm64' if mode=='host' else 'AMD64')
            self.assertEqual(result,control.copy.unavailable());self.assertIs(helper.OwnedJob,original_job)
            if mode in ('build','forced','path','host'):self.assertNotIn('copy',events)

if __name__=='__main__':unittest.main()
