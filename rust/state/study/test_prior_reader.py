import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import prior_reader as study

class Study(unittest.TestCase):
    def make(self, root):
        state = root / ".service-lasso/native-state"
        state.mkdir(parents=True)
        study.seed(root)
        return state

    def test_shapes_are_bounded_and_distinct(self):
        for phase in study.PHASES:
            with self.subTest(phase=phase), tempfile.TemporaryDirectory() as temp:
                root = Path(temp); state = self.make(root)
                study.shape(root, phase)
                current = json.loads((state / "state.json").read_text())
                self.assertEqual(current.get("minimumReaderVersion"), 3 if phase in ("published", "accepted", "committed") else None)
                self.assertEqual((state / "candidate.json").exists(), phase in ("candidate", "staged-journal", "partial-journal", "restaged"))
                self.assertEqual((state / "journal.json").exists(), phase in ("journal", "restaged", "published", "accepted"))
                self.assertEqual(json.loads((state / "accepted.json").read_text()).get("minimumReaderVersion"), 3 if phase in ("accepted", "committed") else None)

    @unittest.skipUnless(os.name == "posix", "Linux capability controls")
    def test_sealed_image_and_parent_capability(self):
        import linux_study
        if not hasattr(os, "memfd_create"): self.skipTest("memfd unavailable")
        fd = linux_study.sealed_image(b"fixture")
        try:
            with self.assertRaises(OSError): os.write(fd, b"changed")
        finally:
            os.close(fd)
        self.assertNotIn("--child", Path(linux_study.__file__).read_text())

    @unittest.skipUnless(os.name == "posix", "Linux fixture parent substitution")
    def test_generated_creation_refuses_replaced_scratch_parent(self):
        import linux_study
        with tempfile.TemporaryDirectory() as temp:
            parent = Path(temp); scratch = parent / "scratch"; scratch.mkdir()
            fd = os.open(scratch, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            original_mkdir = os.mkdir
            def replace_then_create(path, mode=0o777, *, dir_fd=None):
                scratch.rename(parent / "held-parent")
                original_mkdir(scratch)
                return original_mkdir(path, mode, dir_fd=dir_fd)
            try:
                with patch.object(linux_study.os, "mkdir", side_effect=replace_then_create):
                    with self.assertRaises(ValueError): linux_study.create_generated(scratch, fd)
                self.assertEqual(list(scratch.iterdir()), [])
                self.assertEqual(len(list((parent / "held-parent").iterdir())), 1)
            finally:
                os.close(fd)

    @unittest.skipUnless(os.name == "posix", "Linux process controls")
    def test_unreaped_child_and_direct_invocation_refuse(self):
        import linux_study
        with patch.object(linux_study.os, "waitpid", return_value=(0, 0)):
            with self.assertRaisesRegex(ValueError, "surviving fixture child"):
                linux_study.ensure_no_children()
        with patch.object(linux_study.os, "getpid", return_value=123):
            with self.assertRaisesRegex(ValueError, "private PID namespace"):
                linux_study.child(Path("/not-admitted"), -1, -1, study.READERS[0], "", -1)

    @unittest.skipUnless(os.name == "posix", "Linux fixture guards")
    def test_linux_requires_fresh_private_generated_root(self):
        import linux_study
        with tempfile.TemporaryDirectory() as temp:
            parent = Path(temp); invalid = parent / "existing"; invalid.mkdir()
            with self.assertRaises(ValueError): linux_study.validate_generated(invalid)
            root = Path(tempfile.mkdtemp(prefix="reader-mount-", dir=parent))
            linux_study.validate_generated(root)
            (root / "existing").write_bytes(b"retained")
            with self.assertRaises(ValueError): linux_study.validate_generated(root)
            self.assertEqual((root / "existing").read_bytes(), b"retained")

    @unittest.skipUnless(os.name == "posix", "POSIX held namespace")
    def test_held_snapshot_detects_change_links_and_hardlinks(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); state = self.make(root)
            before = study.snapshot_held_posix(root)
            (state / "state.json").write_text("changed")
            self.assertNotEqual(before, study.snapshot_held_posix(root))
            os.link(state / "state.json", state / "hardlink")
            with self.assertRaises(ValueError): study.snapshot_held_posix(root)
            (state / "hardlink").unlink()
            os.symlink(state / "state.json", state / "symlink")
            with self.assertRaises(ValueError): study.snapshot_held_posix(root)

    @unittest.skipUnless(os.name == "posix", "POSIX xattr stability")
    def test_held_snapshot_rejects_changing_security(self):
        with tempfile.TemporaryDirectory() as temp:
            with patch.object(study.os, "listxattr", return_value=["user.test"]), patch.object(study.os, "getxattr", side_effect=[b"old", b"new"]):
                with self.assertRaisesRegex(ValueError, "namespace changed"):
                    study.snapshot_held_posix(Path(temp))

    def test_unproved_custody_refuses(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaisesRegex(RuntimeError, "custody unavailable"):
                study.snapshot(Path(temp))

    def test_image_host_admission_rejects_wrong_architecture(self):
        elf = bytearray(64); elf[:6] = b"\x7fELF\x02\x01"; elf[16:18] = (2).to_bytes(2, "little"); elf[18:20] = (62).to_bytes(2, "little")
        self.assertEqual(study.admit_binary(elf, "linux", "x86_64"), "x64")
        with self.assertRaises(ValueError): study.admit_binary(elf, "linux", "aarch64")
        pe = bytearray(128); pe[:2] = b"MZ"; pe[60:64] = (64).to_bytes(4, "little"); pe[64:68] = b"PE\0\0"; pe[68:70] = (0xaa64).to_bytes(2, "little"); pe[86:88] = (2).to_bytes(2, "little"); pe[88:90] = b"\x0b\x02"
        self.assertEqual(study.admit_binary(pe, "win32", "arm64"), "arm64")
        with self.assertRaises(ValueError): study.admit_binary(pe, "win32", "AMD64")
        with self.assertRaises(ValueError): study.admit_binary(b"bad", "win32", "arm64")

    def test_failed_study_retains_owned_fixture(self):
        with tempfile.TemporaryDirectory() as temp:
            class Failed: returncode = 1
            with patch.object(study, "invoke", return_value=Failed()):
                with self.assertRaises(RuntimeError): study.run(Path("reader"), Path(temp))
            self.assertEqual(len(list(Path(temp).iterdir())), 1)

if __name__ == "__main__":
    unittest.main()
