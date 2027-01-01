"""Bounded controls for the installed cancellation harness."""
import sys
import subprocess
from pathlib import Path
import unittest
import tempfile
from types import SimpleNamespace
from unittest.mock import patch

import installed_cancellation


class CancellationControls(unittest.TestCase):
    def test_trial_matrix_covers_distinct_observations(self):
        rows = list(installed_cancellation.cases())
        self.assertEqual(len(rows), 8)
        self.assertEqual({(x["kind"], x["columns"], x["rows"], x["lostReply"]) for x in rows},
                         {(kind, cols, rows, lost) for kind in ("action", "setup")
                          for cols, rows in ((80, 24), (120, 36)) for lost in (False, True)})
        self.assertTrue(all(x["executePosts"] == x["cancelPosts"] == 1 and
                            x["liveProcessHandlesDrained"] == 2 for x in rows))

    def test_private_scratch_rejects_outside_symlink_and_replacement(self):
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp); base = home / "scratch"; base.mkdir()
            inside = base / "private"; inside.mkdir(mode=0o700)
            outside = home / "outside"; outside.mkdir(mode=0o700)
            with patch.object(installed_cancellation.pwd, "getpwuid", return_value=SimpleNamespace(pw_dir=str(home))):
                with self.assertRaisesRegex(ValueError, "boundary"):
                    with installed_cancellation.private_scratch(str(outside)): pass
                (base / "link").symlink_to(inside, target_is_directory=True)
                with self.assertRaises(OSError):
                    with installed_cancellation.private_scratch(str(base / "link")): pass
                with self.assertRaisesRegex(ValueError, "identity changed"):
                    with installed_cancellation.private_scratch(str(inside)):
                        inside.rename(base / "original")
                        inside.mkdir(mode=0o700)

    def test_standalone_requires_isolated_source_bound_invocation(self):
        script = Path(installed_cancellation.__file__)
        ordinary = subprocess.run([sys.executable, str(script)], capture_output=True, text=True)
        self.assertIn("invoke with python3 -I -B", ordinary.stderr)
        isolated = subprocess.run([sys.executable, "-I", "-B", str(script)], capture_output=True, text=True)
        self.assertIn("test source revision required", isolated.stderr)


if __name__ == "__main__":
    unittest.main()
