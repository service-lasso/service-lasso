"""Regression for the controller's checkout identity boundary."""
import os
import py_compile
import shutil
import sys
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import installed_controller


class SourceIdentityTest(unittest.TestCase):
    def test_git_environment_cannot_hide_dirty_checkout(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "source"
            root.mkdir()
            def git(*args):
                return subprocess.run(["git", "-C", str(root), *args], check=True,
                                      capture_output=True).stdout.decode().strip()
            git("init", "-q")
            tracked = root / "driver.py"
            tracked.write_text("original\n")
            git("add", "driver.py")
            git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "commit", "-qm", "fixture")
            revision = git("rev-parse", "HEAD")
            clean = Path(temp) / "clean"
            clean.mkdir()
            (clean / "driver.py").write_text("original\n")
            fake_module = root / "rust" / "acceptance" / "installed_controller.py"
            with patch.dict(installed_controller.__dict__, {"__file__": str(fake_module)}):
                self.assertEqual(installed_controller.source_identity(revision), revision)
                tracked.write_text("altered\n")
                with patch.dict(os.environ, {"GIT_WORK_TREE": str(clean)}):
                    with self.assertRaisesRegex(ValueError, "changed test source"):
                        installed_controller.source_identity(revision)

    def test_isolated_entrypoint_ignores_poisoned_bytecode(self):
        with tempfile.TemporaryDirectory() as temp:
            source = Path(installed_controller.__file__).resolve().parent
            copy = Path(temp) / "acceptance"
            shutil.copytree(source, copy, ignore=shutil.ignore_patterns("__pycache__"))
            target = copy / "installed_rust.py"
            original = target.read_bytes()
            stamp = target.stat().st_mtime_ns
            poison = b"raise RuntimeError('poisoned cache')\n"
            target.write_bytes(poison + b" " * (len(original) - len(poison)))
            os.utime(target, ns=(stamp, stamp))
            py_compile.compile(str(target), doraise=True)
            target.write_bytes(original)
            os.utime(target, ns=(stamp, stamp))
            result = subprocess.run([sys.executable, "-I", "-B", str(copy / "installed_controller.py")],
                                    capture_output=True, text=True)
            self.assertNotIn("poisoned cache", result.stderr)
            self.assertIn("trusted pins", result.stderr)


if __name__ == "__main__":
    unittest.main()
