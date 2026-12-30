"""Failure-projection controls, with no platform or product claim."""
import json
import queue
import unittest

from windows_diagnostics import primary, receipt


class Diagnostics(unittest.TestCase):
    def test_primary_timeout_and_cleanup_nonzero_remain_distinct(self):
        row = receipt(primary("startup", queue.Empty()), ["owner-exit-nonzero"], 1, "generic-refusal")
        self.assertEqual(row["primary"], dict(stage="startup", reason="readiness-timeout"))
        self.assertEqual(row["cleanup"], ["owner-exit-nonzero"])
        self.assertEqual(row["fixtureDisposition"], "ephemeral-not-exported")

    def test_arbitrary_error_text_is_not_projected(self):
        row = receipt(primary("startup", ValueError("private path and token")), [], None, "other")
        self.assertNotIn("private", json.dumps(row))
        self.assertEqual(row["primary"]["reason"], "other")
        with self.assertRaises(ValueError):
            receipt(None, ["raw path"], None, "empty")


if __name__ == "__main__":
    unittest.main()
