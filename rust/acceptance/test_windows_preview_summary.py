"""Private relay reports project only bounded preview categories."""
import json
import unittest
from windows_reload_driver import availability_category, preview_summary

class Preview(unittest.TestCase):
    def test_availability_projection(self):
        yes = dict(supported=True, available=True)
        value = dict(data=dict(availability=yes, capabilities=[dict(id="service_reload", availability=yes)],
                               mutationBindings=[dict(actionId="service_reload", availability=yes)]))
        self.assertEqual(availability_category(json.dumps(value).encode()), "available")
        value["data"]["mutationBindings"][0]["availability"] = dict(supported=True, available=False)
        self.assertEqual(availability_category(json.dumps(value).encode()), "unavailable")
        self.assertEqual(availability_category(b"{}"), "invalid")

    def test_projection(self):
        def report(rows):
            return json.dumps(dict(calls=rows, screenTail="PRIVATE", submissions=[]))
        path = "/api/operator/v2/services/demo/preview"
        self.assertEqual(preview_summary(report([]))["count"], "zero")
        self.assertEqual(preview_summary(report([["POST", path, 403]]))["statuses"], ["client-error"])
        summary = preview_summary(report([["POST", path, 200], ["POST", path, 503],
                                          ["GET", "/api/operator/v2/services/demo/lifecycle-availability", 200]]))
        self.assertEqual((summary["count"], summary["statuses"]), ("multiple", ["server-error", "success"]))
        self.assertEqual((summary["lifecycleCount"], summary["lifecycleStatuses"]), ("one", ["success"]))
        self.assertEqual((summary["menu"], summary["current"], summary["service"]), ("absent", "absent", "absent"))
        other = preview_summary(report([["GET", "/api/operator/v2/services/@cli/lifecycle-availability", 200],
                                        ["POST", "/api/operator/v2/services/@tui/preview", 403]]))
        self.assertEqual((other["otherLifecycleCount"], other["otherPreviewCount"]), ("one", "one"))
        self.assertEqual(preview_summary("not json")["count"], "unavailable")
        self.assertEqual(preview_summary("not json")["custodyNotice"], "unavailable")
        self.assertEqual(preview_summary("not json")["lifecycleNotice"], "unavailable")
        blocked = json.dumps(dict(calls=[], screenTail="Local custody unconfirmed; Mutations blocked.", submissions=[]))
        self.assertEqual(preview_summary(blocked)["custodyNotice"], "visible")
        self.assertEqual(preview_summary(report([]))["custodyNotice"], "absent")
        lifecycle = json.dumps(dict(calls=[], screenTail="Core lifecycle unavailable", submissions=[]))
        self.assertEqual(preview_summary(lifecycle)["lifecycleNotice"], "visible")
        self.assertEqual(preview_summary(lifecycle)["custodyNotice"], "absent")
        self.assertEqual(preview_summary(blocked)["lifecycleNotice"], "absent")

if __name__ == "__main__":
    unittest.main()
