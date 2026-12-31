"""Generated Windows custody controls; never invoke prior readers."""
import os
from pathlib import Path
import tempfile
import unittest

@unittest.skipUnless(os.name == "nt", "Windows native handles")
class WindowsSnapshot(unittest.TestCase):
    def test_hardlink_and_preopened_writer_refuse(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); member = root / "member"
            member.write_bytes(b"fixture")
            windows_snapshot.snapshot(root)
            os.link(member, root / "linked")
            with self.assertRaises(ValueError): windows_snapshot.snapshot(root)
            (root / "linked").unlink()
            with member.open("r+b"):
                with self.assertRaises(ValueError): windows_snapshot.snapshot(root)

    def test_reparse_point_refuses(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); target = root / "target"; target.mkdir()
            try:
                os.symlink(target, root / "link", target_is_directory=True)
            except OSError:
                self.skipTest("symlink privilege unavailable")
            with self.assertRaises(ValueError): windows_snapshot.snapshot(root)

if __name__ == "__main__": unittest.main()
