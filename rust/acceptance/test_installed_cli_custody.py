"""Regression controls for bounded CLI process-group teardown."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

from installed_rust import run_cli


class CliCustody(unittest.TestCase):
    def test_identity_failure_kills_inherited_pipe_child(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / "launcher.py"
            pidfile = root / "child.pid"
            script.write_text("import os, subprocess, sys, time\n"
                              "p=subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])\n"
                              "open(sys.argv[1], 'w').write(str(p.pid))\n"
                              "time.sleep(60)\n")
            started = time.monotonic()
            with self.assertRaises(ValueError):
                run_cli([sys.executable, str(script), str(pidfile)], root, dict(os.environ),
                        {"launcher": Path('/dev/null'), "cli_image": Path('/dev/null')}, timeout=1)
            self.assertLess(time.monotonic() - started, 7)
            self.assertTrue(pidfile.exists(), "child must be running before refusal")
            pid = int(pidfile.read_text())
            stat = Path(f"/proc/{pid}/stat")
            if stat.exists():
                self.assertEqual(stat.read_text().split()[2], 'Z')

    def test_direct_fallback_preserves_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli([sys.executable, '-c', "print('ok')"], Path(tmp), dict(os.environ), None)
            self.assertEqual((result.returncode, result.stdout), (0, b'ok\n'))


if __name__ == '__main__':
    unittest.main()
