import unittest
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_msvc_cleanup_detail as detail
import windows_reader_msvc_job_detail as base

class CleanupDetail(unittest.TestCase):
    def test_self_probe_is_fixed_and_nonthrowing(self):
        for value,label in ((True,'inside'),(False,'outside'),(None,'unavailable')):
            obs=detail.Observation(); sentinel=obs.membership_probe('job',lambda job:value)
            self.assertEqual(obs.membership,label);self.assertIsNone(sentinel.close())
        obs=detail.Observation();obs.membership_probe(None,lambda _job:(_ for _ in ()).throw(OSError('private')))
        self.assertEqual(obs.membership,'unavailable')
    def test_cleanup_calls_preserve_results_and_failures(self):
        obs=detail.Observation();seen=[]
        def cleanup():
            self.assertEqual(obs.active_call(lambda:1)(),1)
            self.assertEqual(obs.call('abort',lambda:seen.append('abort'))(),None)
            with self.assertRaises(ValueError): obs.call('close',lambda:(_ for _ in ()).throw(ValueError('private')))()
        obs.scope(cleanup)()
        self.assertEqual((obs.active,obs.abort,obs.close),('nonzero','returned','raised'))
        self.assertEqual(seen,['abort']);self.assertFalse(obs.inside)
    def test_restores_wrappers_and_validates_closed_output(self):
        class Job:
            def active(self): return 0
            def abort(self,*_): pass
            def close(self): pass
        class Image:
            def close(self): pass
        helper=SimpleNamespace(OwnedJob=Job,settle=lambda *_:None,HeldImage=Image)
        before=(helper.OwnedJob,helper.settle,helper.HeldImage,Job.active,Job.abort,Job.close)
        row=base.unavailable()
        with patch.object(base,'run',return_value=row):
            result=detail.run(helper,(),None,None,None,None,None,None,None,Job,object,lambda _:False,detail.Observation())
        self.assertTrue(detail.valid(result))
        self.assertEqual((helper.OwnedJob,helper.settle,helper.HeldImage,Job.active,Job.abort,Job.close),before)
        bad=dict(result);bad['cleanupAbort']='private';self.assertFalse(detail.valid(bad))
    def test_pre_spawn_probe_and_existing_cleanup_sequence(self):
        events=[]
        class Job:
            def __init__(self,*_args,before_spawn=None,**_kwargs):
                events.append('construct');self.observer=before_spawn(self);events.append('spawn')
            def active(self): events.append('active');return 0
            def abort(self,*_): events.append('abort')
            def close(self): events.append('close')
        class Image:
            def close(self): events.append('image-close')
        def settle(job,_handles):
            job.active();job.close();events.append('settled')
        helper=SimpleNamespace(OwnedJob=Job,settle=settle,HeldImage=Image)
        def fake(*_args):
            job=helper.OwnedJob();helper.settle(job,[]);helper.HeldImage().close()
            return base.unavailable()
        def probe(_job): events.append('probe');return False
        with patch.object(base,'run',side_effect=fake):
            result=detail.run(helper,(),None,None,None,None,None,None,None,Job,object,probe,detail.Observation())
        self.assertEqual(events,['construct','probe','spawn','active','close','settled','image-close'])
        self.assertEqual((result['controllerMembership'],result['cleanupActiveLast'],result['cleanupClose'],result['imageClose']),('outside','zero','returned','returned'))
        self.assertTrue(detail.valid(result))
    def test_run_exception_restores_all(self):
        class Job:
            def active(self): return 0
            def abort(self,*_): pass
            def close(self): pass
        class Image:
            def close(self): pass
        helper=SimpleNamespace(OwnedJob=Job,settle=lambda *_:None,HeldImage=Image)
        before=(helper.OwnedJob,helper.settle,helper.HeldImage,Job.active,Job.abort,Job.close)
        with patch.object(base,'run',side_effect=ValueError('private')):
            with self.assertRaises(ValueError): detail.run(helper,(),None,None,None,None,None,None,None,Job,object,lambda _:False,detail.Observation())
        self.assertEqual((helper.OwnedJob,helper.settle,helper.HeldImage,Job.active,Job.abort,Job.close),before)
if __name__=='__main__': unittest.main()
