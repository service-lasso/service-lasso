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


if __name__ == "__main__": unittest.main()
