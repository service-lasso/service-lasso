"""Closed diagnostic controls; never run a reader."""
import json
import unittest
from windows_diagnostic import Closed

class Dummy:
    _testMethodName = "test_hardlink_and_preopened_writer_refuse"

class Diagnostic(unittest.TestCase):
    def test_only_fixed_stage_is_emitted(self):
        for message, expected in (("fixture named identity", "named-identity"),
                                  ("fixture directory identity changed", "directory-identity"),
                                  ("fixture directory security changed", "directory-security"),
                                  ("private /path token", "unavailable")):
            result = Closed()
            result.record(Dummy(), "error", (ValueError, ValueError(message), None))
            encoded = json.dumps(result.rows)
            self.assertEqual(result.rows[Dummy._testMethodName]["stage"], expected)
            self.assertNotIn("private", encoded)
            self.assertNotIn("/path", encoded)
        result = Closed()
        result.record(Dummy(), "fail", (AssertionError, AssertionError("rename-was-allowed"), None))
        self.assertEqual(result.rows[Dummy._testMethodName]["stage"], "rename-allowed")

    def test_duplicate_or_unknown_test_rejected(self):
        result = Closed()
        result.record(Dummy(), "pass")
        with self.assertRaises(RuntimeError):
            result.record(Dummy(), "pass")
        class Unknown: _testMethodName = "unknown"
        with self.assertRaises(RuntimeError):
            Closed().record(Unknown(), "pass")

if __name__ == "__main__": unittest.main()
