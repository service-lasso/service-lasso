"""Failure and archive custody controls, separate from actual consumer qualification."""
import contextlib
import io
import json
import os
import shutil
import sys
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import terminal_consumers as subject
import terminal_catalog_ui as catalog_ui
from types import SimpleNamespace


class ConsumerCustody(unittest.TestCase):
    def archive_source(self, member):
        with tempfile.TemporaryDirectory(prefix="terminal-source-control-") as name:
            root = Path(name)
            local, work = root / "local", root / "work"
            local.mkdir()
            work.mkdir()
            def run(args, **kwargs):
                if "archive" in args:
                    with tarfile.open(fileobj=kwargs["stdout"], mode="w") as archive:
                        archive.addfile(member, io.BytesIO(b"x" * member.size) if member.isfile() else None)
                return subprocess.CompletedProcess(args, 0)
            with patch.dict(os.environ, LASSO_ACCEPTANCE_TUI_SOURCE=str(local)), patch.object(subject.subprocess, "run", side_effect=run):
                return subject.source(root, work, subject.RUST, ["rust"])

    def test_links_and_parent_escape_are_refused(self):
        for name, kind in [("rust/link", tarfile.SYMTYPE), ("../outside", tarfile.REGTYPE), ("/outside", tarfile.REGTYPE)]:
            with self.subTest(name=name):
                member = tarfile.TarInfo(name)
                member.type = kind
                member.linkname = "outside"
                with self.assertRaises(ValueError):
                    self.archive_source(member)

    def test_regular_source_is_admitted(self):
        member = tarfile.TarInfo("rust/member")
        member.size = 3
        self.assertRegex(self.archive_source(member), r"^[a-f0-9]{64}$")

    def test_reference_tree_mismatch_refuses_before_archive(self):
        with tempfile.TemporaryDirectory(prefix="terminal-tree-control-") as name:
            root = Path(name)
            with patch.dict(os.environ, LASSO_ACCEPTANCE_TUI_SOURCE=name), patch.object(subject.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(subject.subprocess, "check_output", return_value=b"0" * 40):
                with self.assertRaisesRegex(ValueError, "reference API tree changed"):
                    subject.source(root, root, subject.GO, [])
            self.assertFalse((root / "source.tar").exists())

    def test_catalog_pin_failure_precedes_process_access_or_scratch(self):
        with tempfile.TemporaryDirectory(prefix="terminal-catalog-pin-control-") as name:
            root = Path(name)
            bundle = root / "bundle"
            bundle.mkdir()
            binary = root / "tui"
            binary.write_bytes(b"untrusted fixture")
            (bundle / "catalog_terminal.py").write_bytes(b"untrusted fixture")
            scratch = root / "must-not-be-created"
            args = SimpleNamespace(bundle=str(bundle), binary=str(binary), scratch=str(scratch), pid=os.getpid())
            with patch.object(catalog_ui.os, "pidfd_open", create=True) as process_access:
                with self.assertRaises(ValueError):
                    catalog_ui.run(args)
                process_access.assert_not_called()
            self.assertFalse(scratch.exists())

    @unittest.skipUnless(sys.platform == "linux", "Linux pidfd custody")
    def test_actual_detached_descendant_drains_on_timeout_signal_and_driver_exit(self):
        root = Path(tempfile.mkdtemp(prefix="terminal-owned-descendant-"))
        try:
            driver = root / "driver.py"
            driver.write_text("import os,subprocess,sys,time\nsubprocess.Popen([sys.executable,'-c','import time;time.sleep(60)'],start_new_session=True)\nif sys.argv[1]=='hard-exit':os._exit(23)\ntime.sleep(60)\n")
            code = r"""
import json,signal,sys
from pathlib import Path
sys.path.insert(0,sys.argv[1])
import terminal_catalog_ui as subject
mode=sys.argv[3]
def interrupt(captured):
    if mode in ('interrupt','recapture') and captured>=1:
        if mode=='recapture':
            def unavailable(_self):raise RuntimeError('injected recapture unavailable')
            subject.terminal_ui_custody.Custody.capture=unavailable
        signal.raise_signal(signal.SIGTERM)
try:
    subject.owned_child(['/usr/bin/python3','-B',sys.argv[2],mode],{'PATH':''},Path('/usr/bin/python3'),timeout=.8,on_capture=interrupt)
except subject.OwnedChildFailure as error:
    assert error.known_drained and error.captured>=1
    assert error.drained is (mode!='recapture')
    assert error.capture_uncertain is (mode=='recapture')
    expected={'timeout':'TimeoutExpired','interrupt':'InterruptedError','hard-exit':'ValueError','recapture':'InterruptedError'}[mode]
    assert error.reason==expected,(mode,error.reason)
    print(json.dumps({'case':mode,'originalHandlesExited':True,'capturedDescendants':error.captured}))
else:
    raise AssertionError('failed driver unexpectedly succeeded')
"""
            for mode in ["timeout", "interrupt", "hard-exit", "recapture"]:
                run = subprocess.run(["/usr/bin/python3", "-B", "-c", code, str(Path(__file__).parent.resolve()), str(driver), mode],
                                     capture_output=True, text=True, timeout=20)
                self.assertEqual(run.returncode, 0, run.stderr)
                receipt = json.loads(run.stdout)
                self.assertTrue(receipt["originalHandlesExited"])
                self.assertGreaterEqual(receipt["capturedDescendants"], 1)
        except BaseException:
            print("Retained failed owned descendant fixture", root, file=sys.stderr)
            raise
        else:
            shutil.rmtree(root)

    def test_build_failure_and_interruption_retain_private_fixture(self):
        for error in [ValueError("closed fixture failure"), KeyboardInterrupt()]:
            with self.subTest(kind=type(error).__name__), tempfile.TemporaryDirectory(prefix="terminal-failure-control-") as name:
                directory = Path(name) / "retained"
                def fail(_root, target):
                    (target / "witness").write_bytes(b"retained evidence")
                    raise error
                stderr = io.StringIO()
                with patch.object(subject, "build", side_effect=fail), contextlib.redirect_stderr(stderr):
                    with self.assertRaises(type(error)):
                        subject.execute(name, name, directory)
                self.assertEqual((directory / "witness").read_bytes(), b"retained evidence")
                self.assertFalse((directory / "receipt.json").exists())
                self.assertEqual(json.loads(stderr.getvalue())["retainedTerminalConsumerFixture"], str(directory))
                self.assertEqual(directory.stat().st_mode & 0o777, 0o700)


if __name__ == "__main__":
    unittest.main()
