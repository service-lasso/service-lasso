"""A clean controller exit cannot hide an orphaned terminal."""
from pathlib import Path
import select
import os
import time
from unittest.mock import patch
import shutil
import sys
import subprocess
import tempfile
import unittest

from installed_recovery import Custody
from installed_reload import keyboard, require_live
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

    def test_driver_exit_before_observation_drains_unreaped_group(self):
        image = Path(shutil.which("sleep")).resolve()
        driver = """
import subprocess,sys
p = subprocess.Popen([sys.argv[1], '12'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
open(sys.argv[2], 'w').write(str(p.pid))
"""
        with tempfile.TemporaryDirectory() as root, Custody(timeout=3) as held:
            pidfile = Path(root) / "pid"
            handles = []
            def delay_observation(_pid):
                until = time.monotonic() + 3
                while not pidfile.exists() and time.monotonic() < until:
                    time.sleep(.01)
                handles.append(os.pidfd_open(int(pidfile.read_text())))
                time.sleep(.2)
                return set()
            try:
                with patch("installed_reload.children", side_effect=delay_observation):
                    with self.assertRaisesRegex(ValueError, "unobserved terminal"):
                        keyboard([sys.executable, "-I", "-c", driver, image, pidfile], root,
                                 {"PATH": ""}, held, digest(image.read_bytes()))
                self.assertTrue(select.select(handles, [], [], 2)[0])
            finally:
                for handle in handles:
                    os.close(handle)

    def test_observer_failure_drains_terminal_process(self):
        image = Path(shutil.which("sleep")).resolve()
        driver = "import subprocess,sys,time; subprocess.Popen([sys.argv[1], '12']); time.sleep(12)"
        def interrupt():
            raise RuntimeError("controlled observer failure")
        with tempfile.TemporaryDirectory() as root, Custody(timeout=3) as held:
            with self.assertRaisesRegex(RuntimeError, "controlled observer failure"):
                keyboard([sys.executable, "-I", "-c", driver, image], root, {"PATH": ""},
                         held, digest(image.read_bytes()), observe=interrupt)
            self.assertTrue(select.select([held.handles["terminal"]], [], [], 2)[0])

    def test_dead_held_service_is_not_stable_owner(self):
        proc = subprocess.Popen([shutil.which("true")])
        handle = os.pidfd_open(proc.pid)
        try:
            proc.wait(timeout=3)
            with self.assertRaisesRegex(ValueError, "original service exited"):
                require_live(handle)
        finally:
            os.close(handle)
