"""Closed diagnostic categories never emit fixture data."""
import json
import subprocess
import unittest

from windows_package_diagnostics import project


class PackageDiagnostics(unittest.TestCase):
    def test_closed_phase_and_detail(self):
        self.assertEqual(project("build-tui-producer", ValueError("producer script materialization"))["detail"],
                         "producer script materialization")
        sentinel = "private generated value"
        value = project("build-core", ValueError(sentinel))
        self.assertEqual(value["detail"], "unclassified")
        self.assertNotIn(sentinel, json.dumps(value))
        self.assertEqual(project("cold-cli", KeyError("private key"))["reason"], "KeyError")
        self.assertEqual(project("cold-cli", FileNotFoundError("private path"))["reason"], "OSError")
        validation = project("supervised-validation", ValueError("partial receipt"))
        self.assertEqual(validation["detail"], "partial receipt")
        self.assertEqual(project("supervised-receipt", OSError("private path"))["reason"], "OSError")
        self.assertNotIn("private path", json.dumps(project("supervised-receipt", OSError("private path"))))
        with self.assertRaises(ValueError):
            project("unrecognized-phase", ValueError("bad"))

    def test_called_process_output_is_hash_only(self):
        sentinel = b"private generated output"
        value = project("build-cli", subprocess.CalledProcessError(1, "private command", output=sentinel))
        self.assertEqual(len(value["capturedOutputSha256"]), 64)
        self.assertNotIn("private", json.dumps(value))


if __name__ == "__main__":
    unittest.main()
