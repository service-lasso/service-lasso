"""No public endpoints. Challenge and identity rejection tests."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import client_inputs
import dashboard_inputs as d


class Dashboard(unittest.TestCase):
    @patch("client_inputs.build", side_effect=ValueError("absent"))
    def test_missing_build_marks_both(self, build):
        seen = []
        def check(name, fn):
            with self.assertRaises(RuntimeError):
                fn()
            seen.append(name)
        client_inputs.run_consumers(check, Path.cwd(), Path("/unused"), dashboard=True)
        self.assertEqual(len(seen), 10)
        for name in ("certificates-pinned", "http-history-pinned"):
            self.assertEqual(seen.count(name), 1)

    def test_fresh_completion_and_held_inputs(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            inputs = {name:root / name for name in ("driver", "client", "host")}
            for path in inputs.values():
                path.write_bytes(b"generated")
            def trial():
                return d.trial("http-history", root, root, inputs, "revision")
            def complete(command, **kwargs):
                self.assertTrue(kwargs["check"])
                nonce = kwargs["env"]["LASSO_CLIENT_CHALLENGE"]
                return subprocess.CompletedProcess(command, 0, f"http-history verified {nonce}\n".encode())
            with patch.object(d.subprocess, "run", side_effect=complete):
                result = trial()
                self.assertFalse(result["qualified"])
                self.assertEqual(set(result["participants"]), set(inputs))
            for bad in [b"", b"http-history verified stale\n", b"extra\n"]:
                with patch.object(d.subprocess, "run", return_value=subprocess.CompletedProcess([],0,bad)):
                    with self.assertRaises(ValueError):
                        trial()
            with patch.object(d.subprocess, "run", side_effect=subprocess.CalledProcessError(1,"node")):
                with self.assertRaises(subprocess.CalledProcessError):
                    trial()
            def replace(*args, **kwargs):
                old = inputs["client"]
                old.rename(root / "previous")
                old.write_bytes(b"generated")
                return complete(*args, **kwargs)
            with patch.object(d.subprocess, "run", side_effect=replace):
                with self.assertRaises(ValueError):
                    trial()
            inputs["driver"].unlink()
            with self.assertRaises(ValueError):
                trial()
