"""Private relay reports project only bounded preview categories."""
import json
import unittest
from windows_reload_driver import preview_summary

class Preview(unittest.TestCase):
    def test_projection(self):
        def report(rows):
            return json.dumps(dict(calls=rows, screenTail="PRIVATE", submissions=[]))
        path = "/api/operator/v2/services/demo/preview"
        self.assertEqual(preview_summary(report([])), dict(count="zero", statuses=[]))
        self.assertEqual(preview_summary(report([["POST", path, 403]])), dict(count="one", statuses=["client-error"]))
        self.assertEqual(preview_summary(report([["POST", path, 200], ["POST", path, 503]])),
                         dict(count="multiple", statuses=["server-error", "success"]))
        self.assertEqual(preview_summary("not json"), dict(count="unavailable", statuses=[]))

if __name__ == "__main__":
    unittest.main()
