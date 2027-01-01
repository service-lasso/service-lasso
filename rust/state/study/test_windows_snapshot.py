"""Generated Windows custody controls; never invoke prior readers."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

@unittest.skipUnless(os.name == "nt", "Windows native handles")
class WindowsSnapshot(unittest.TestCase):
    def _check_identity_representations(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); (root / "member").write_bytes(b"fixture")
            nested = root / "nested"; nested.mkdir(); (nested / "member").write_bytes(b"nested")
            windows_snapshot.snapshot(root)
            original = Path.lstat
            class AlternateIdentity:
                def __init__(self, value): self.value = value
                def __getattr__(self, name): return getattr(self.value, name)
                @property
                def st_dev(self): return self.value.st_dev + 0x100000000
                @property
                def st_ino(self): return self.value.st_ino + 0x10000000000000000
            def alternate(path, *args, **kwargs):
                return AlternateIdentity(original(path, *args, **kwargs))
            with patch.object(Path, "lstat", alternate):
                windows_snapshot.snapshot(root)
                with windows_snapshot.HeldChain(root) as held:
                    held.verify()

    def test_hardlink_and_preopened_writer_refuse(self):
        self._check_identity_representations()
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

    def test_held_root_denies_rename_and_allows_child_mutation(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            parent = Path(tmp); root = parent / "fixture"; root.mkdir()
            held = windows_snapshot.HeldChain(root)
            try:
                (root / "member").write_bytes(b"fixture")
                try:
                    root.rename(parent / "substitute")
                except OSError:
                    pass
                else:
                    self.fail("rename-was-allowed")
                held.verify()
            finally:
                held.close()
            self.assertEqual((root / "member").read_bytes(), b"fixture")

    def test_preopened_security_writer_refuses(self):
        import ctypes
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); member = root / "member"; member.write_bytes(b"fixture")
            windows_snapshot.snapshot(root)  # Require the ordinary baseline before the negative.
            handle = windows_snapshot.kernel.CreateFileW(str(member), 0x00040000, 7, None, 3, 0x00200000, None)
            if not handle or handle == windows_snapshot.INVALID:
                self.fail("security writer unavailable")
            try:
                with self.assertRaises(ValueError): windows_snapshot.snapshot(root)
            finally:
                if not windows_snapshot.kernel.CloseHandle(handle): self.fail("handle close")

    def test_same_size_replacement_after_enumeration_refuses(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); member = root / "member"; member.write_bytes(b"old")
            windows_snapshot.snapshot(root)  # Require baseline success before replacement.
            original = Path.lstat
            swapped = False
            def replace_after_stat(path, *args, **kwargs):
                nonlocal swapped
                result = original(path, *args, **kwargs)
                if path == member and not swapped:
                    swapped = True
                    member.rename(root / "displaced")
                    member.write_bytes(b"new")
                return result
            with patch.object(Path, "lstat", replace_after_stat):
                with self.assertRaises(ValueError): windows_snapshot.snapshot(root)
            self.assertTrue(swapped, "replacement-hook-not-reached")

    def test_reparse_point_refuses(self):
        import windows_snapshot
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp); target = root / "target"; target.mkdir()
            windows_snapshot.snapshot(root)  # Require baseline success before link creation.
            try:
                os.symlink(target, root / "link", target_is_directory=True)
            except OSError:
                self.skipTest("symlink privilege unavailable")
            with self.assertRaises(ValueError): windows_snapshot.snapshot(root)

if __name__ == "__main__": unittest.main()
