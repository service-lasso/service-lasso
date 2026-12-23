"""Controller failure tests with no live processes or external state."""
import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import run


class Coverage(unittest.TestCase):
    def test_only_successful_calls_count(self):
        ref = {"tools": {"a": "hash", "b": "hash"}, "resources": ["r"], "templates": ["t"]}
        receipt = {"ok": True, "evidence": {"tools": ["a"], "denied": ["b"], "resources": ["r"]}}
        self.assertEqual(run.missing(ref, {"mcp": receipt}),
                         {"tools": ["b"], "resources": [], "templates": ["t"]})
        receipt["ok"] = False
        self.assertEqual(run.missing(ref, {"mcp": receipt}), run.missing(ref, {}))
        self.assertEqual(run.missing(ref, {})["tools"], ["a", "b"])


class Disposition(unittest.TestCase):
    def test_exact_requires_a_named_passing_case(self):
        for output in ["running 0 tests", "test other ... ok", "test required ... ignored"]:
            with patch.object(run.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, output)):
                with self.assertRaises(RuntimeError):
                    run.exact_case("core", "lifecycle", "required")


    def test_unconfirmed_shutdown_preserves_workspace(self):
        for timeout in (True, False):
            with self.subTest(timeout=timeout), tempfile.TemporaryDirectory() as root:
                base = Path(root)
                for name in ["lasso-api", "lasso-gateway", "lasso-process-custodian",
                             "lasso-process-fixture", "examples/acceptance"]:
                    binary = base / (name + run.EXE)
                    binary.parent.mkdir(exist_ok=True)
                    binary.touch()
                bundle = base / "proof"
                bundle.mkdir()
                receipt = bundle / "temp" / "receipt"

                def fault(args, **kwargs):
                    receipt.write_bytes(b"retained")
                    if timeout:
                        raise subprocess.TimeoutExpired(args, 120)
                    return subprocess.CompletedProcess(args, 1, json.dumps({
                        "ok": False, "passed": [], "failed": "shutdown"}))

                log = io.StringIO()
                with (patch.object(run, "BIN", base), patch.object(run, "build"),
                      patch.object(tempfile, "mkdtemp", return_value=str(bundle)),
                      patch.object(subprocess, "run", side_effect=fault),
                      contextlib.redirect_stderr(log),
                      self.assertRaises(subprocess.TimeoutExpired if timeout else RuntimeError)):
                    run.native()
                self.assertEqual(receipt.read_bytes(), b"retained")
                self.assertIn(str(bundle), log.getvalue())


if __name__ == "__main__":
    unittest.main()
