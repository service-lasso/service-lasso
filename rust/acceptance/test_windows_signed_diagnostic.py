"""Closed event projection never exports raw test output."""
import unittest
import windows_signed_diagnostic as diagnostic


class Diagnostic(unittest.TestCase):
    def test_closed_projection(self):
        raw = (b'Windows signed update: {"event":"ready","private":"sensitive"}\n'
               b'Windows signed update: {"event":"activated","private":"sensitive"}\n'
               b'bounded gateway event private path or data')
        row = diagnostic.project(b'test result: FAILED. 0 passed; 1 failed', raw, 1)
        self.assertEqual(row, dict(exit="nonzero", events=["ready", "activated"],
                                   panic="event-unavailable", result="one-failure"))
        self.assertNotIn("sensitive", repr(row))
        self.assertEqual(diagnostic.project(b"", b'Windows signed update: {"event":"untrusted"}\n', 1)["events"], ["invalid"])
        self.assertEqual(diagnostic.project(b"x" * 65537, b"", 1)["exit"], "unavailable")


if __name__ == "__main__": unittest.main()
