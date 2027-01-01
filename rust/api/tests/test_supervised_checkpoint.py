"""Ordering and failure controls for supervised fixture checkpoint."""
import unittest
from supervised_checkpoint import Checkpoint


class Fixtures:
    def __init__(self):
        self.events = []
        self.marker_bytes = b"active"
        self.tree = {"marker": b"", "effect": b"x"}
        self.fail_wait = False
        self.identity_changed = False
    def processes(self, owner, binaries):
        fixture = self
        class Processes:
            def wait(self, deadline):
                fixture.events.append(("wait", deadline))
                if fixture.fail_wait: raise RuntimeError("unknown owner")
                fixture.marker_bytes = b""
            def close(self): fixture.events.append("process-close")
        return Processes()
    def marker(self, path):
        fixture = self
        class Marker:
            def verify(self, expected):
                fixture.events.append("marker-verify")
                if fixture.identity_changed or fixture.marker_bytes != expected:
                    raise RuntimeError("marker unavailable")
            def close(self): fixture.events.append("marker-close")
        return Marker()
    def full_tree(self, workspace):
        self.events.append("tree")
        return dict(self.tree)
    def same_tree(self, before, after):
        if before != after: raise RuntimeError("tree changed")
    def checkpoint(self):
        return Checkpoint(object(), {}, "marker", self.processes, self.marker, self.full_tree, self.same_tree)


class Controls(unittest.TestCase):
    def test_retirement_precedes_baseline_and_comparison(self):
        f = Fixtures(); checkpoint = f.checkpoint()
        with self.assertRaises(RuntimeError): checkpoint.capture("workspace")
        checkpoint.settle(23)
        before = checkpoint.capture("workspace")
        checkpoint.compare(before, "workspace")
        self.assertLess(f.events.index(("wait", 23)), f.events.index("tree"))
        checkpoint.close()
        self.assertEqual(f.events[-2:], ["marker-close", "process-close"])

    def test_unknown_identity_dirty_marker_and_late_tree_write_refused(self):
        f = Fixtures(); checkpoint = f.checkpoint(); f.fail_wait = True
        with self.assertRaises(RuntimeError): checkpoint.settle(23)
        with self.assertRaises(RuntimeError): checkpoint.capture("workspace")
        f.fail_wait = False; checkpoint.settle(23)
        f.identity_changed = True
        with self.assertRaises(RuntimeError): checkpoint.capture("workspace")
        f.identity_changed = False; f.marker_bytes = b"dirty"
        with self.assertRaises(RuntimeError): checkpoint.capture("workspace")
        f.marker_bytes = b""; before = checkpoint.capture("workspace")
        f.tree["late"] = b"write"
        with self.assertRaises(RuntimeError): checkpoint.compare(before, "workspace")
        checkpoint.close()


if __name__ == "__main__": unittest.main()
