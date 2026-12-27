import os
from pathlib import Path
import tempfile
import unittest
from checkpoint import snapshot, require_contention


class Checkpoint(unittest.TestCase):
    def test_participants(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            marker = root / "lease"
            data = root / "state.json"
            data.write_bytes(b"1")
            seen = []
            def take():
                return snapshot(root, {marker: 0}, seen.append)
            with self.assertRaises(AssertionError):
                take()
            marker.touch()
            first = take()
            self.assertEqual(seen, [marker])
            data.write_bytes(b"2")
            self.assertNotEqual(first, take())
            data.write_bytes(b"1")
            marker.rename(root / "old")
            marker.touch()
            (root / "old").unlink()
            self.assertNotEqual(first, take())
            marker.write_bytes(b"x")
            with self.assertRaises(AssertionError):
                take()

    @unittest.skipUnless(os.name == "nt", "Windows byte locks")
    def test_real_lock(self):
        import msvcrt
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "lease"
            with path.open("wb") as fd:
                with self.assertRaises(AssertionError):
                    require_contention(path)
                msvcrt.locking(fd.fileno(), msvcrt.LK_NBLCK, 1)
                require_contention(path)
            with self.assertRaises(AssertionError):
                require_contention(path)
