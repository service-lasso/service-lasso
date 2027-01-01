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
                return exit_code[0]
            def poll(self): return None if timed_out[0] else exit_code[0]
        class Job:
            def __init__(self, argv, **kwargs):
                order.append("spawn"); self.process = Process()
                self.bound = kwargs["before_resume"](self.process.pid)
                order.append("resume")
                kwargs["stdout"].write(b"payload")
                kwargs["stderr"].write(b"error: linking with secret\nCalledProcessError: rust/api/Cargo.toml")
            def wait_empty(self, handles, timeout):
                self.assert_handles = handles; order.append("empty")
                if empty_fails[0]: raise ValueError("job not empty")
            def active(self): order.append("active"); return 1
            def close(self): order.append("close")
            def abort(self, handles):
                order.append("abort")
                if empty_fails[0] and observed_member not in handles: raise AssertionError("member not held")
                if cleanup_fails[0]: raise OSError("private failure")
        class Held:
            def __init__(self, *args): order.append("held")
            def close(self): order.append("held-close")
        modules = {"windows_owned_job": types.SimpleNamespace(OwnedJob=Job),
                   "windows_process_handles": types.SimpleNamespace(Held=Held)}
        class Member:
            def close(self): order.append("member-close")
        observed_member = Member()
        def observe(job):
            order.append("observe")
            return [observed_member], dict(state="complete", count="one", basenameClasses=["cargo"])
        modules["windows_owned_members"] = types.SimpleNamespace(observe=observe)
        timed_out = [False]; exit_code = [0]; cleanup_fails = [False]; empty_fails = [False]
        with patch.dict(sys.modules, modules):
            result = windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual(result, b"payload")
            self.assertEqual(order, ["spawn", "held", "resume", "wait", "empty", "close", "held-close"])
            order.clear()
            class RejectHeld:
                def __init__(self, *args):
                    order.append("held-refused")
                    raise ValueError("generated refusal")
            with patch.dict(sys.modules, {"windows_process_handles": types.SimpleNamespace(Held=RejectHeld)}):
                with self.assertRaises(windows_owned_build.BuildFailure) as failed_bind:
                    windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
                self.assertEqual(failed_bind.exception.stage, "owner-bind")
                self.assertEqual(order, ["spawn", "held-refused"])
            order.clear(); timed_out[0] = True
            with self.assertRaises(windows_owned_build.BuildFailure) as caught:
                windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual(caught.exception.disposition, "abort-verified")
            self.assertEqual((caught.exception.stage, caught.exception.root_exit, caught.exception.remaining),
                             ("root-wait", "live", "nonzero"))
            self.assertEqual(order, ["spawn", "held", "resume", "wait", "active", "abort", "held-close"])
            order.clear(); timed_out[0] = False; exit_code[0] = 1
            with self.assertRaises(windows_owned_build.BuildFailure) as failed:
                windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual((failed.exception.stage, failed.exception.root_exit, failed.exception.remaining,
                              failed.exception.disposition, failed.exception.builder_stage, failed.exception.stderr_class),
                             ("exit-status", "nonzero", "zero", "verified-job-empty", "api", "cargo-link"))
            self.assertEqual(order, ["spawn", "held", "resume", "wait", "empty", "close", "held-close"])
            order.clear(); timed_out[0] = True; cleanup_fails[0] = True
            with self.assertRaises(windows_owned_build.BuildFailure) as unknown:
                windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual(unknown.exception.disposition, "unknown")
            self.assertEqual(unknown.exception.stderr_class, "unavailable")
            order.clear(); timed_out[0] = False; cleanup_fails[0] = False; empty_fails[0] = True; exit_code[0] = 0
            with self.assertRaises(windows_owned_build.BuildFailure) as leftover:
                windows_owned_build.run([sys.executable], cwd="/", env={}, timeout=1)
            self.assertEqual((leftover.exception.stage, leftover.exception.root_exit, leftover.exception.remaining,
                              leftover.exception.disposition, leftover.exception.member_exit),
                             ("job-empty", "zero", "nonzero", "abort-verified", "observed-exited"))
            self.assertEqual(leftover.exception.member_observation["basenameClasses"], ["cargo"])
            self.assertEqual(order, ["spawn", "held", "resume", "wait", "empty", "active", "observe", "abort", "member-close", "held-close"])


if __name__ == "__main__":
    unittest.main()
