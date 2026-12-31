"""Generated-only checkpoint controls; no product processes or service state."""
import os
from pathlib import Path
import tempfile
import unittest

from cooperative_direct_checkpoint import ACTIVE, Marker, same_tree


class DirectCheckpoint(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.path = self.root / "marker"

    def marker(self, content=ACTIVE):
        self.path.write_bytes(content)
        if os.name != "nt": self.path.chmod(0o600)
        held = Marker(self.path)
        self.addCleanup(held.close)
        return held

    def test_active_to_retired_and_late_writer(self):
        held = self.marker()
        with self.assertRaises(RuntimeError): held.verify(b"")
        self.path.write_bytes(b"")
        held.verify(b"")
        self.path.write_bytes(b"late")
        with self.assertRaises(RuntimeError): held.verify(b"")

    def test_missing_dirty_and_replaced_refused(self):
        with self.assertRaises(OSError): Marker(self.path)
        self.path.write_bytes(b"dirty")
        if os.name != "nt": self.path.chmod(0o600)
        with self.assertRaises(RuntimeError): Marker(self.path)
        self.path.unlink()
        held = self.marker()
        replacement = self.root / "replacement"
        replacement.write_bytes(ACTIVE)
        if os.name != "nt": replacement.chmod(0o600)
        os.replace(replacement, self.path)
        with self.assertRaises(RuntimeError): held.verify(ACTIVE)

    def test_unrelated_tree_mutation_refused(self):
        before = {"lease": b"", "data/effects": b"x"}
        same_tree(before, dict(before))
        for after in ({**before, "other": b"x"}, {**before, "data/effects": b"changed"}):
            with self.assertRaises(RuntimeError): same_tree(before, after)


if __name__ == "__main__":
    unittest.main()
