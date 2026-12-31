"""Portable controls for build Job sequencing; native custody is checked separately."""
import sys
import types
import unittest
from unittest.mock import patch

import windows_owned_build


class OwnedBuild(unittest.TestCase):
    def test_job_empty_before_output_acceptance_and_abort_on_timeout(self):
        order = []
        class Process:
            pid = 7
            def wait(self, timeout):
                order.append("wait")
                if timed_out[0]:
                    raise TimeoutError()
                return 0
        class Job:
            def __init__(self, argv, **kwargs):
                order.append("spawn"); self.process = Process()
                kwargs["stdout"].write(b"payload")
            def wait_empty(self, handles, timeout):
                self.assert_handles = handles; order.append("empty")
            def close(self): order.append("close")
            def abort(self, handles): order.append("abort")
        class Held:
            def __init__(self, *args): order.append("held")
            def close(self): order.append("held-close")
        modules = {"windows_owned_job": types.SimpleNamespace(OwnedJob=Job),
                   "windows_process_handles": types.SimpleNamespace(Held=Held)}
        timed_out = [False]
        with patch.dict(sys.modules, modules):
            result = windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual(result, b"payload")
            self.assertEqual(order, ["spawn", "held", "wait", "empty", "close", "held-close"])
            order.clear(); timed_out[0] = True
            with self.assertRaises(windows_owned_build.BuildFailure) as caught:
                windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual(caught.exception.disposition, "forced-job-cleanup")
            self.assertEqual(order, ["spawn", "held", "wait", "abort", "held-close"])


if __name__ == "__main__":
    unittest.main()
