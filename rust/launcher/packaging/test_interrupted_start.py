"""Negative controls for the archive-bound interruption proof."""
import json
import unittest

from interrupted_start import verify_stop


class StopReceipt(unittest.TestCase):
    def test_only_single_blocked_command_within_budget(self):
        valid = dict(schema="service-lasso.workspace-lifecycle.v1", action="start", ok=False,
                     outcome="blocked", apiReachable=False, apiUrl=None, instanceId=None,
                     ownerPid=None, blockers=["runtime:launch_unconfirmed"])
        raw = json.dumps(valid).encode()
        verify_stop(1, raw, .1)
        for code, output, elapsed in [(0, raw, .1), (1, raw, 2.5), (1, raw, -1),
                                      (1, b"", .1), (1, raw + raw, .1),
                                      (1, b'{"ok":true,' + raw[1:], .1)]:
            with self.subTest(code=code, output=output, elapsed=elapsed):
                with self.assertRaises(ValueError):
                    verify_stop(code, output, elapsed)
        for key, value in dict(action="restart", ok=True, outcome="started", apiReachable=True,
                               schema="other", blockers=[], apiUrl="http://127.0.0.1:1",
                               ownerPid=1, instanceId="prior").items():
            with self.subTest(key=key):
                with self.assertRaises(ValueError):
                    verify_stop(1, json.dumps({**valid, key: value}).encode(), .1)


if __name__ == "__main__":
    unittest.main()
