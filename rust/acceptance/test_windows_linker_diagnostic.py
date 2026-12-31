"""Closed provenance/cleanup diagnostic controls."""
import json
from pathlib import Path
import tempfile
import unittest

from windows_linker_diagnostic import cause, project, write
from windows_linker_provenance import ProvenanceFailure


class Diagnostic(unittest.TestCase):
    def test_preserves_primary_and_cleanup_without_raw_data(self):
        primary = cause("tool-provenance", ProvenanceFailure("linker-version", "build-failure", "abort-verified"))
        cleanup = cause("cleanup", OSError("private path and host"))
        row = project("win32-x64", "a"*40, "123", "1", [primary, cleanup], "ephemeral-not-exported")
        self.assertEqual([item["phase"] for item in row["causes"]], ["tool-provenance", "cleanup"])
        self.assertNotIn("private", json.dumps(row))
        with tempfile.TemporaryDirectory() as root:
            write(Path(root) / "diagnostic.json", row)
        for invalid in (dict(primary, toolDetail="C:/private"), dict(primary, toolDetail="over-limit"), dict(primary, toolDetail="path", toolStage="sysroot")):
            with self.assertRaises(ValueError): project("win32-x64", "a"*40, "123", "1", [invalid], "removed")
        good = cause("tool-provenance", ProvenanceFailure("linker-chain", "value-error", "not-applicable", "over-limit"))
        self.assertEqual(project("win32-x64", "a"*40, "123", "1", [good], "removed")["causes"][0]["toolDetail"], "over-limit")
        altered = dict(primary, toolStage="C:/private")
        with self.assertRaises(ValueError): project("win32-x64", "a"*40, "123", "1", [altered], "removed")


if __name__ == "__main__": unittest.main()
