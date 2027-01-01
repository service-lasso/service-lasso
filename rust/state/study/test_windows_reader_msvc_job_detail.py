import unittest
from unittest.mock import patch
from types import SimpleNamespace
import windows_reader_msvc_job_detail as detail
import windows_reader_msvc_stage as stage

class Detail(unittest.TestCase):
    def test_existing_calls_and_deadline_are_observed(self):
        calls=[]; obs=detail.Observation(lambda: 11)
        class Job:
            def active(self): calls.append('active'); return 1
            def wait_empty_until(self, handles, deadline):
                self.active(); handles[0].exited(0); raise ValueError('private')
        class Held:
            def exited(self, timeout): calls.append(('held',timeout)); return False
        helper=SimpleNamespace(settle=lambda *_:calls.append('settle'))
        result=stage.unavailable();result.update(prerequisiteStage='complete',selectedInputs='held-and-rechecked',waitResult='zero',stage='job-empty')
        original=(Job.active,Job.wait_empty_until,Held.exited,helper.settle)
        def fake(*_args):
            try: Job().wait_empty_until([Held()],10)
            except ValueError: pass
            helper.settle(None,[])
            return result.copy()
        with patch.object(stage,'run',side_effect=fake):
            value=detail.run(helper,(),None,None,None,None,None,None,None,Job,Held,obs)
        self.assertEqual((value['entryBudget'],value['activeLast'],value['heldLast'],value['deadlineAfter'],value['drainWait'],value['cleanupCall']),('expired','nonzero','live','expired','raised','returned'))
        self.assertEqual(calls,['active',('held',0),'settle']);self.assertTrue(detail.valid(value))
        self.assertEqual((Job.active,Job.wait_empty_until,Held.exited,helper.settle),original)
    def test_calls_fail_closed_and_cleanup_error_preserved(self):
        obs=detail.Observation(lambda: 1); obs.inside=True
        def fail(*_a,**_k): raise OSError('private')
        for function in (obs.wrap_active(fail),obs.wrap_held(fail),obs.wrap_cleanup(fail)):
            with self.assertRaises(OSError): function(None)
        self.assertEqual((obs.active,obs.held,obs.cleanup),('raised','raised','raised'))
    def test_clock_failure_does_not_prevent_original_wait(self):
        obs=detail.Observation(lambda: (_ for _ in ()).throw(OSError()))
        self.assertEqual(obs.wrap(lambda *_:'same')(None,[],10),'same')
        self.assertEqual((obs.entry,obs.deadline,obs.wait),('unavailable','unavailable','returned'))
    def test_closed_schema(self):
        row=detail.unavailable();self.assertTrue(detail.valid(row))
        for key in ('activeLast','heldLast','deadlineAfter','cleanupCall'):
            bad=dict(row);bad[key]='private';self.assertFalse(detail.valid(bad))
if __name__=='__main__': unittest.main()
