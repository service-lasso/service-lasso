"""Controller negatives only. Positive installation requires independent real archives."""
import io
import os
import subprocess
import sys
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import installed_rust as proof


class Installed(unittest.TestCase):
    @unittest.skipUnless(hasattr(os, "pidfd_open"), "Linux pidfds required")
    def test_successful_owner_exit_cannot_mask_live_descendant(self):
        from installed_recovery import Custody
        import hashlib
        import select
        command = ("import os,select; pid=os.fork(); "
                   "select.select([0],[],[],15) if not pid else print(pid,flush=True)")
        with subprocess.Popen([sys.executable, "-c", command],
                              stdout=subprocess.PIPE, stdin=subprocess.PIPE) as owner:
            pid = int(owner.stdout.readline())
            handle = os.pidfd_open(pid)
            try:
                self.assertEqual(owner.wait(timeout=5), 0)
                with self.assertRaisesRegex(ValueError, "live owned descendant"):
                    with Custody(timeout=.1) as held:
                        held.hold(pid, "fixture", hashlib.sha256(Path(sys.executable).read_bytes()).hexdigest())
            finally:
                owner.stdin.close()
                try:
                    self.assertTrue(select.select([handle], [], [], 5)[0])
                finally:
                    os.close(handle)

    def test_decode(self):
        for data in (b'{"same":false,"same":true}', b'{"nested":{"k":1,"k":0}}',
                     b'NaN', b'Infinity', b'{}{}', b'\xff'):
            with self.assertRaises(ValueError):
                proof.decode(data)

    def test_untrusted_members_never_run(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(
                proof.subprocess, "Popen") as execute:
            archive = Path(directory) / "demo.tar.gz"
            for kind in ("wrong digest", "duplicate", "link", "mode", "traversal",
                         "directory", "truncated", "foreign host", "missing"):
                with self.subTest(kind=kind):
                    with tarfile.open(archive, "w:gz") as out:
                        member = tarfile.TarInfo("../escape" if kind == "traversal" else "cli")
                        member.mode = 0o777 if kind == "mode" else 0o755
                        if kind == "link":
                            member.type = tarfile.SYMTYPE
                            member.linkname = "outside"
                        elif kind == "directory":
                            member.type = tarfile.DIRTYPE
                        data = bytearray(64)
                        data[:6] = b"\x7fELF\x02\x01"
                        data[16] = 2
                        data[18] = 183 if kind == "foreign host" else 62
                        if kind == "truncated":
                            data = data[:6]
                        member.size = len(data)
                        for _ in range(2 if kind == "duplicate" else 1):
                            out.addfile(member, io.BytesIO(data))
                    pin = dict(path=str(archive), version="test", revision="a" * 40,
                               sha256=proof.digest(archive.read_bytes()))
                    if kind == "wrong digest":
                        pin["sha256"] = "0" * 64
                    with self.assertRaises(ValueError):
                        proof.unpack(pin, {"cli", "other"} if kind == "missing" else {"cli"})
                    self.assertFalse((Path(directory) / "escape").exists())
            execute.assert_not_called()

    def test_release_pair(self):
        with patch.object(proof, "verify") as verify:
            pin = dict(version="test", revision="0" * 40, sha256="1" * 64)
            pair = dict(core=pin, cli=pin)
            for candidates in (dict(prior=pair), dict(prior=pair, current=pair)):
                with self.assertRaises(ValueError):
                    proof.rehearse(candidates, None, None, None)
            verify.assert_not_called()


if __name__ == "__main__":
    unittest.main()
