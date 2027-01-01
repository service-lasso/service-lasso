"""Generated phase must drain its owned Job even on observation failure."""
import unittest
from io import BytesIO
from unittest.mock import patch

import windows_cargo_linker_phase as phase


class PhaseTests(unittest.TestCase):
    def exercise(self, *, observe_error=False, candidates=1, code=0, late_observer=False, late_close=False, partial_capture=False, abort_error=False):
        events = []
        clock = [0.0]
        diagnostic = {}
        class Held:
            def close(self):
                events.append('held-close')
                if late_close: clock[0] = 2.0
        class Observer:
            def __init__(self, job, path, handle): events.append('attach')
            def settle(self):
                events.append('settle')
                if observe_error: raise ValueError('observer')
                if late_observer: clock[0] = 2.0
                return [Held() for _ in range(candidates)]
        class Process:
            def __init__(self):
                self.stdout, self.stderr = BytesIO(b'output'), BytesIO(b'')
            def wait(self, timeout): events.append('root-exit'); return code
        class Job:
            def __init__(self, argv, **kwargs):
                self.process = Process()
                self.bound = Held()
                if 'before_spawn' in kwargs: kwargs['before_spawn'](self)
            def wait_empty(self, handles, timeout): events.append(('empty', len(handles)))
            def close(self): events.append('job-close')
            def abort(self, handles):
                events.append(('abort', len(handles)))
                if abort_error: raise OSError('private cleanup')
        def start_capture(capture):
            capture.threads[0].start()
            capture.started = 1
            raise RuntimeError('private')
        from contextlib import nullcontext
        capture_patch = patch.object(phase.Capture, 'start', start_capture) if partial_capture else nullcontext()
        original_finish = phase.Capture.finish
        def finish_capture(capture, *args):
            events.append('capture-finish')
            return original_finish(capture, *args)
        with patch.object(phase, 'PhaseWitness', Observer), patch.object(phase.time, 'monotonic', side_effect=lambda: clock[0]), patch.object(phase.Capture, 'finish', finish_capture), capture_patch:
            if observe_error or code or late_observer or late_close or partial_capture:
                expected = RuntimeError if partial_capture else TimeoutError if late_observer or late_close else ValueError
                with self.assertRaises(expected) as caught:
                    phase.run(['cargo'], cwd='.', env={}, timeout=1, job_factory=Job,
                              bind=lambda pid: Held(), expected=('linker', Held()), diagnostic=diagnostic)
                if abort_error: self.assertIsInstance(caught.exception.__cause__, OSError)
            else:
                out, err, witnessed = phase.run(['cargo'], cwd='.', env={}, timeout=1,
                                                 job_factory=Job, bind=lambda pid: Held(),
                                                 expected=('linker', Held()), diagnostic=diagnostic)
                self.assertEqual((out, err, witnessed), (b'output', b'', bool(candidates)))
        events.append(('disposition', diagnostic['disposition']))
        events.append(('stage', diagnostic['stage']))
        return events

    def test_observed_and_empty_remain_distinct(self):
        self.assertIn(('empty', 2), self.exercise(candidates=1))
        self.assertIn(('empty', 1), self.exercise(candidates=0))

    def test_observer_failure_aborts_owned_job(self):
        events = self.exercise(observe_error=True)
        self.assertIn(('abort', 1), events)
        self.assertIn('held-close', events)

    def test_nonzero_exit_is_not_success(self):
        events = self.exercise(code=1)
        self.assertIn('job-close', events)
        self.assertNotIn(('abort', 1), events)

    def test_late_observer_exhausts_same_phase_deadline(self):
        events = self.exercise(late_observer=True)
        self.assertIn(('abort', 2), events)
        self.assertIn(('disposition', 'abort-verified'), events)
        self.assertIn(('stage', 'job-empty'), events)
        self.assertNotIn(('empty', 2), events)

    def test_late_handle_close_cannot_return_success(self):
        events = self.exercise(late_close=True)
        self.assertIn('job-close', events)

    def test_partial_capture_start_aborts_job(self):
        events = self.exercise(partial_capture=True)
        self.assertIn(('abort', 2), events)

    def test_abort_failure_still_settles_capture_and_handles(self):
        events = self.exercise(observe_error=True, abort_error=True)
        self.assertIn('capture-finish', events)
        self.assertIn('held-close', events)
        self.assertIn(('disposition', 'unknown'), events)
        self.assertIn(('stage', 'observer-settle'), events)


if __name__ == '__main__': unittest.main()
