"""Negative controls for the pinned client and old-reader builder."""
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import client_inputs as c


class Inputs(unittest.TestCase):
    def test_unsafe_archive(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / "source.tar"
            for name, kind in (("../outside", tarfile.REGTYPE), ("rust/link", tarfile.SYMTYPE),
                               ("/rust/outside", tarfile.REGTYPE), ("other/file", tarfile.REGTYPE)):
                with tarfile.open(archive, "w") as source:
                    member = tarfile.TarInfo(name)
                    member.type = kind
                    source.addfile(member, io.BytesIO())
                with self.assertRaises(ValueError):
                    c.extract(archive, directory)

    @patch("client_inputs.build", side_effect=OSError("private"))
    def test_missing_inputs_fail_every_consumer(self, build):
        seen = set()
        def check(name, run):
            with self.assertRaisesRegex(RuntimeError, "^OSError$"):
                run()
            seen.add(name)
        c.run_consumers(check, Path.cwd(), Path("/unused"))
        self.assertEqual(build.call_count, 2)
        self.assertEqual(len(seen), 8)
        self.assertIn("fleet-http-client", seen)
        self.assertIn("selected-actions-pinned", seen)

    def test_changed_probe_never_runs(self):
        with tempfile.TemporaryDirectory() as directory:
            probe = Path(directory) / "probe"
            probe.write_bytes(b"changed")
            def check(name, run):
                with self.assertRaisesRegex(ValueError, "before proof"):
                    run()
            with patch("client_inputs.build", return_value=(probe, {"sha256": "0" * 64})), \
                    patch("client_inputs.subprocess.run") as launch:
                c.run_consumers(check, Path.cwd(), Path("/unused"))
                launch.assert_not_called()
