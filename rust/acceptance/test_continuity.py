"""No external services. Exercise receipt validation and dispatch failure paths."""
import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

import continuity as c


class Evidence(unittest.TestCase):
    def test_exact_shape_and_exit(self):
        for _, fields in c.TRIALS.values():
            row = dict(fields, ok=True, trial="example")
            raw = json.dumps(row).encode()
            self.assertTrue(c.assess(raw, 0, row)["ok"])
            self.assertFalse(c.assess(raw, 1, row)["ok"])
            for key, value in row.items():
                missing = row.copy()
                del missing[key]
                for candidate in (missing, dict(row, **{key: None}),
                                  dict(row, **{key: float(value) if key != "trial" else "old"})):
                    self.assertFalse(c.assess(json.dumps(candidate).encode(), 0, row)["ok"])
            for bad in (b'{"ok":true,' + raw[1:], b'{"private":42,' + raw[1:],
                        raw + raw, b'\xff', raw + b' ' * c.receipts.LIMIT, b'[]', b'NaN'):
                self.assertEqual(c.assess(bad, 0, row),
                                 {"ok": False, "error": "invalidContinuityEvidence"})

    @patch("continuity.sys.platform", "linux")
    @patch("continuity.platform.machine", return_value="x86_64")
    def test_dispatch_including_three_independent_capacity_trials(self, _):
        root, binary = Path("/workspace"), Path("/bins")
        for mode in ("good", "replay", "timeout", "missing", "nonzero"):
            calls = []

            def collect(argv, cwd, evaluate):
                self.assertEqual(cwd, root)
                self.assertEqual(argv[2], binary)
                calls.append(argv)
                fields = next(f for path, f in c.TRIALS.values() if root / "rust" / path == argv[1])
                trial = argv[3]
                if len(calls) == 7:
                    if mode == "timeout":
                        raise subprocess.TimeoutExpired("driver", 900)
                    if mode == "missing":
                        raise FileNotFoundError("private path")
                    if mode == "replay":
                        trial = calls[-2][3]
                return evaluate(json.dumps(dict(fields, trial=trial, ok=True)).encode(),
                                int(len(calls) == 7 and mode == "nonzero"))

            with patch.object(c.receipts, "collect_receipt", collect):
                result = c.run(root, binary)
            self.assertEqual(result["ok"], mode == "good")
            self.assertEqual(len(set(a[3] for a in calls)), 7)
            self.assertEqual(sum(a[1].name == "http-capacity.mjs" for a in calls), 3)
            self.assertNotIn("private", str(result))

    def test_no_other_host_credit(self):
        for system, machine in [("linux", "arm64"), ("darwin", "x86_64"), ("win32", "amd64")]:
            with patch("continuity.sys.platform", system), patch("continuity.platform.machine", return_value=machine):
                self.assertFalse(c.run(None, None)["ok"])


if __name__ == "__main__":
    unittest.main()
