"""A clean controller exit cannot hide an orphaned terminal."""
from pathlib import Path
import select
import shutil
import sys
import tempfile
import unittest

from installed_recovery import Custody
from installed_reload import keyboard
from installed_rust import digest


@unittest.skipUnless(sys.platform == "linux", "Linux pidfd trial")
class ReloadExit(unittest.TestCase):
    def test_early_driver_exit_fails_and_drains_observed_process(self):
        image = Path(shutil.which("sleep")).resolve()
        driver = """
import subprocess,sys,time
subprocess.Popen([sys.argv[1], '12'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(.6)
"""
        with tempfile.TemporaryDirectory() as root, Custody(timeout=3) as held:
            with self.assertRaisesRegex(ValueError, "forced terminal cleanup"):
                keyboard([sys.executable, "-I", "-c", driver, image], root, {"PATH": ""},
                         held, digest(image.read_bytes()))
            self.assertTrue(select.select([held.handles["terminal"]], [], [], 2)[0])
