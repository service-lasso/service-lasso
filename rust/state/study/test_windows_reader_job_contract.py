"""Portable failure-order controls; native Windows Job semantics remain unproved."""
import ctypes
import importlib.util
from pathlib import Path
import types
import unittest
from unittest.mock import Mock, patch

class NativeFunction:
    def __call__(self, *args):
        return 1

class NativeLibrary:
    def __getattr__(self, name):
        return NativeFunction()

def load():
    spec = importlib.util.spec_from_file_location('reader_job_contract', Path(__file__).with_name('windows_reader_job.py'))
    module = importlib.util.module_from_spec(spec)
    with patch('os.name', 'nt'), patch.object(ctypes, 'WinDLL', return_value=NativeLibrary(), create=True):
        spec.loader.exec_module(module)
    return module

class FailureOrder(unittest.TestCase):
    def setUp(self):
        self.job = load()
        self.job.create = Mock(return_value=1)
        self.job.close = Mock(return_value=True)
        self.job.failure = Mock(side_effect=ValueError('api unavailable'))
        self.job.subprocess = types.SimpleNamespace(Popen=Mock(side_effect=AssertionError('must not spawn')))

    def test_missing_binding_fails_before_job_creation(self):
        with self.assertRaisesRegex(ValueError, 'binding'):
            self.job.OwnedJob(['generated'])
        self.job.create.assert_not_called()

    def test_policy_failure_or_unconfirmed_refuses_before_spawn(self):
        for setter, getter in ((False, True), (True, False), (True, True)):
            self.job.set_job = Mock(return_value=setter)
            self.job.query = Mock(return_value=getter)
            self.job.create.reset_mock(); self.job.close.reset_mock()
            with self.assertRaises(ValueError):
                self.job.OwnedJob(['generated'], before_resume=lambda pid: object())
            self.job.subprocess.Popen.assert_not_called()
            self.job.close.assert_called_once()

    def test_confirmed_policy_is_queried_before_spawn(self):
        events = []
        def set_policy(*args):
            events.append('set')
            return True
        def read_policy(handle, kind, pointer, size, returned):
            events.append('query')
            ctypes.cast(pointer, ctypes.POINTER(self.job.ExtendedLimits)).contents.basic.flags = 0x2000
            return True
        def spawn(*args, **kwargs):
            events.append('spawn')
            raise RuntimeError('controlled stop')
        self.job.set_job = set_policy
        self.job.query = read_policy
        self.job.subprocess.Popen.side_effect = spawn
        with self.assertRaisesRegex(RuntimeError, 'controlled stop'):
            self.job.OwnedJob(['generated'], before_resume=lambda pid: object())
        self.assertEqual(events, ['set', 'query', 'spawn'])
        self.job.close.assert_called_once()

    def test_binding_refusal_terminates_suspended_child_without_resume(self):
        self.job.set_job = Mock(return_value=True)
        def read_policy(handle, kind, pointer, size, returned):
            ctypes.cast(pointer, ctypes.POINTER(self.job.ExtendedLimits)).contents.basic.flags = 0x2000
            return True
        def membership(handle, job, pointer):
            ctypes.cast(pointer, ctypes.POINTER(self.job.wintypes.BOOL)).contents.value = 1
            return True
        self.job.query = read_policy
        self.job.in_job = membership
        self.job.assign = Mock(return_value=True)
        self.job.open_thread = Mock(return_value=2)
        self.job.sole_thread = Mock(return_value=3)
        self.job.thread_pid = Mock(return_value=123)
        self.job.resume = Mock(return_value=1)
        self.job.terminate = Mock(return_value=True)
        process = Mock(pid=123, _handle=1)
        process.poll.return_value = None
        self.job.subprocess.Popen = Mock(return_value=process)
        with self.assertRaisesRegex(ValueError, 'binding'):
            self.job.OwnedJob(['generated'], before_resume=lambda pid: None)
        self.job.resume.assert_not_called()
        self.job.terminate.assert_called_once()
        process.wait.assert_called_once()

if __name__ == '__main__':
    unittest.main()
