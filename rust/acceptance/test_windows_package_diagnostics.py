"""Closed diagnostic categories never emit fixture data."""
import json
import subprocess
import unittest

from windows_package_diagnostics import project
from windows_owned_build import BuildFailure, stderr_projection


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

    def test_owned_build_projection_is_closed(self):
        sentinel = b"private generated path"
        raw = b"error: linking with x\n" + sentinel + b"\nCalledProcessError: cargo rust/api/Cargo.toml"
        stage, kind = stderr_projection(raw)
        self.assertEqual((stage, kind), ("api", "cargo-link"))
        self.assertEqual(stderr_projection(b"CalledProcessError: rust\\\\launcher\\\\Cargo.toml"),
                         ("launcher", "unclassified"))
        error = BuildFailure("abort-verified", "job-empty", "zero", "nonzero", stage, kind)
        value = project("build-core", error)
        self.assertEqual(value["ownedStage"], "job-empty")
        self.assertEqual(value["remainingMembersBeforeCleanup"], "nonzero")
        observed = dict(state="complete", count="one", basenameClasses=["cargo"])
        observed_error = BuildFailure("abort-verified", "job-empty", "zero", "nonzero", stage, kind,
                                      observed, "observed-exited")
        self.assertEqual(project("build-core", observed_error)["membersBeforeCleanup"], observed)
        with self.assertRaises(ValueError):
            BuildFailure("abort-verified", "job-empty", "zero", "nonzero", stage, kind, observed, "unknown")
        observed["basenameClasses"].append("private-name")
        with self.assertRaises(ValueError): project("build-core", observed_error)
        self.assertNotIn("private", json.dumps(value))
        error.stage = "private path"
        with self.assertRaises(ValueError):
            project("build-core", error)
        with self.assertRaises(ValueError):
            BuildFailure("unknown", "private path")
        with self.assertRaises(ValueError):
            BuildFailure("unknown", stderr_class="cargo-link")
        with self.assertRaises(ValueError):
            BuildFailure("verified-job-empty", remaining="nonzero")
        self.assertEqual(stderr_projection(b"random private output"), ("unavailable", "unclassified"))
        self.assertEqual(stderr_projection(b"FileNotFoundError: C:\\private\\release\\lasso-api.exe"),
                         ("api-output", "builder-file-missing"))
        self.assertEqual(stderr_projection(b"PermissionError: [WinError 32] private"),
                         ("unavailable", "builder-sharing"))

    def test_called_process_output_is_hash_only(self):
        sentinel = b"private generated output"
        value = project("build-cli", subprocess.CalledProcessError(1, "private command", output=sentinel))
        self.assertEqual(len(value["capturedOutputSha256"]), 64)
        self.assertNotIn("private", json.dumps(value))


if __name__ == "__main__":
    unittest.main()
