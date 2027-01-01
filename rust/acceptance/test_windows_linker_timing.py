"""Conservative root-to-whole-Job timing controls."""
import unittest
from windows_linker_timing import TimedJob, elapsed_ms


class Timing(unittest.TestCase):
    def test_last_live_instant_includes_delayed_exit_observation(self):
        states = iter([None, 0]); times = iter([0.0, 10.0, 10.5, 31.001])
        class Process:
            def poll(self): return next(states)
        class Job:
            process = Process()
            def wait_empty(self, handles, timeout): self.handles = handles
        raw = Job(); timing = {}; witness = object()
        job = TimedJob(raw, timing, lambda: [witness], clock=lambda: next(times))
        self.assertIsNone(job.process.poll())
        self.assertEqual(timing["lastAlive"], 0.0)
        self.assertEqual(job.process.poll(), 0)
        job.wait_empty([], 1)
        self.assertEqual(raw.handles, [witness])
        self.assertGreater(elapsed_ms(timing), 30000)
        self.assertEqual(elapsed_ms({"rootObserved": 1, "jobVerified": 2}), "unavailable")
        self.assertGreater(elapsed_ms(dict(lastAlive=0.0, rootObserved=1.0, jobVerified=30.0001)), 30000)

    def test_observer_failure_cannot_prevent_abort(self):
        events=[]
        class Job:
            process=object()
            def abort(self,handles): events.append(('abort',handles))
        def failure():
            events.append(('observer',None))
            raise ValueError('private')
        witness=object()
        job=TimedJob(Job(),{},lambda:[witness],after_close=lambda:events.append(('source-close',None)),before_settle=failure)
        with self.assertRaises(ValueError): job.abort([])
        self.assertEqual(events,[('observer',None),('abort',[witness]),('source-close',None)])

    def test_observer_shutdown_time_is_in_exit_bound(self):
        clock=[0.0];timing={'lastAlive':0.0,'rootObserved':1.0}
        class Job:
            process=object()
            def wait_empty(self,handles,timeout): clock[0]+=1
        def stop(): clock[0]=31.0
        job=TimedJob(Job(),timing,lambda:[],clock=lambda:clock[0],before_settle=stop)
        job.wait_empty([],5)
        self.assertEqual(elapsed_ms(timing),32000)


if __name__ == "__main__": unittest.main()
