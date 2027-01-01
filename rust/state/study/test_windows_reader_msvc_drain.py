import unittest
from unittest.mock import patch
import windows_reader_msvc_drain as drain
import windows_reader_msvc_stage as stage

class Drain(unittest.TestCase):
    def test_budget_and_original_result(self):
        for now, expected in ((9, 'positive'), (10, 'expired')):
            seen=[]; observation=drain.Observation(lambda: now)
            def original(job, handles, deadline): seen.append((job,handles,deadline)); return 'same'
            self.assertEqual(observation.wrap(original)('job',['held'],10),'same')
            self.assertEqual((observation.entry,observation.wait),(expected,'returned'))
            self.assertEqual(seen,[('job',['held'],10)])
    def test_observation_failure_never_interrupts_wait(self):
        observation=drain.Observation(lambda: (_ for _ in ()).throw(OSError('private')))
        self.assertEqual(observation.wrap(lambda *_: 'same')(None,[],1),'same')
        self.assertEqual(observation.entry,'unavailable')
        self.assertEqual(observation.wait,'returned')
    def test_wait_and_capture_failures_are_independent(self):
        observation=drain.Observation(lambda:0)
        def broken(*_args, **_kwargs): raise ValueError('private')
        with self.assertRaises(ValueError): observation.wrap(broken)(None,[],1)
        self.assertEqual(observation.wait,'raised')
        self.assertEqual(observation.capture,'not-entered')
        with self.assertRaises(ValueError): observation.wrap_capture(broken)(None)
        self.assertEqual(observation.capture,'raised')
        self.assertEqual(observation.wrap_capture(lambda *_:'same')(None),'same')
        self.assertEqual(observation.capture,'raised')
    def test_wrapper_restores_originals_on_exception(self):
        class Job:
            def wait_empty_until(self,*_args): pass
        before=Job.wait_empty_until
        capture=stage.control.cargo_observation.Capture
        before_capture=capture.finish
        with patch.object(stage,'run',side_effect=ValueError('private')):
            with self.assertRaises(ValueError):
                drain.run(None,(),None,None,None,None,None,None,None,Job,drain.Observation())
        self.assertIs(Job.wait_empty_until,before)
        self.assertIs(capture.finish,before_capture)
    def test_integrated_projection_and_cleanup_after_observed_errors(self):
        class Job:
            def wait_empty_until(self,*_args): raise ValueError('private')
        original=Job.wait_empty_until
        capture=stage.control.cargo_observation.Capture
        original_capture=capture.finish
        result=stage.unavailable()
        result.update(prerequisiteStage='complete',selectedInputs='held-and-rechecked',waitResult='zero',stage='job-empty')
        calls=[]
        def fake_run(*_args):
            try: Job().wait_empty_until([],10)
            except ValueError: calls.append('job-failed')
            class BadCapture:
                pass
            try: capture.finish(BadCapture(), 0, lambda: 0)
            except BaseException: calls.append('capture-failed')
            calls.append('cleanup')
            return result.copy()
        with patch.object(stage,'run',side_effect=fake_run):
            value=drain.run(None,(),None,None,None,None,None,None,None,Job,drain.Observation(lambda:0))
        self.assertEqual((value['entryBudget'],value['drainWait'],value['captureFinish']),('positive','raised','raised'))
        self.assertTrue(drain.valid(value)); self.assertEqual(calls,['job-failed','capture-failed','cleanup'])
        self.assertIs(Job.wait_empty_until,original); self.assertIs(capture.finish,original_capture)
    def test_closed_schema(self):
        result=drain.unavailable(); self.assertTrue(drain.valid(result))
        result['captureFinish']='private'; self.assertFalse(drain.valid(result))
        result=drain.unavailable();result['entryBudget']='positive';self.assertFalse(drain.valid(result))

if __name__=='__main__': unittest.main()
