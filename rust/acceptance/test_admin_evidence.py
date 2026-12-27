"""Synthetic controller tests. Only a real installed run can qualify."""
import copy
import json
import unittest
from admin_evidence import ROUTES, assess, decode

PIN = ("example/repo", "v1", "example.tar.gz", "a" * 64)


def receipt():
    launch = dict(dashboard=True, invalidLoginDenied=True, observerDenied=True, gaps=[],
                  endpoints=[dict(path=p, status=200) for p in sorted(ROUTES)])
    pair = dict(complete=True, restartRevoked=True, logoutRevoked=True,
                launches=[launch, copy.deepcopy(launch)])
    return dict(**pair, populated=copy.deepcopy(pair), suite="admin", ok=True,
                qualified=True, staged=False, proxy="b" * 64, html="c" * 64,
                catalog=dict(zip(("repo", "tag", "asset", "sha256"), PIN)))


class TestAdmin(unittest.TestCase):
    def test_decode(self):
        good = json.dumps(receipt()).encode()
        self.assertEqual(decode(good, 0, PIN)["endpointChecks"], 40)
        for bad in [good[:-1], good + good, b'{"ok":false,' + good[1:],
                    good.replace(b'200', b'NaN'), good.replace(b'200', b'Infinity'),
                    b'[' * 10000, b'\xff', b" " * (256 * 1024) + good]:
            self.assertEqual(decode(bad, 0, PIN), {
                "ok": False, "exitCode": 0, "error": "invalidInstalledAdminEvidence"})

    def refused(self, value, code=0):
        self.assertEqual(assess(value, code, PIN),
                         dict(ok=False, exitCode=code, error="invalidInstalledAdminEvidence"))

    def test_complete(self):
        self.assertEqual(assess(receipt(), 0, PIN),
                         dict(ok=True, exitCode=0, launches=4, endpointChecks=40))

    def test_pin_source_and_exit(self):
        self.refused(receipt(), 1)
        for key in PIN_FIELDS:
            data = receipt()
            data["catalog"][key] = "private"
            self.refused(data)
        for key, bad in [("staged", True), ("staged", 0), ("qualified", False),
                         ("ok", 1), ("html", None), ("proxy", "private"),
                         ("failed", "private"), ("populated", [])]:
            self.refused(dict(receipt(), **{key: bad}))

    def test_each_launch(self):
        for name in ("fresh", "populated"):
            for index in range(2):
                for defect in ("duplicate", "status", "missing", "extra", "gap", "invalid",
                               "observer", "logout", "restart", "short", "unhashable"):
                    data = receipt()
                    pair = data if name == "fresh" else data[name]
                    row = pair["launches"][index]
                    routes = row["endpoints"]
                    if defect == "duplicate":
                        routes[0] = routes[1]
                    elif defect == "status":
                        routes[0]["status"] = 503
                    elif defect == "missing":
                        routes.pop()
                    elif defect == "extra":
                        routes[0]["text"] = "private"
                    elif defect == "gap":
                        row["gaps"].append("private")
                    elif defect == "invalid":
                        row["invalidLoginDenied"] = False
                    elif defect == "observer":
                        del row["observerDenied"]
                    elif defect == "logout":
                        pair["logoutRevoked"] = False
                    elif defect == "restart":
                        pair["restartRevoked"] = False
                    elif defect == "short":
                        pair["launches"].pop()
                    else:
                        routes[0]["path"] = []
                    self.refused(data)


PIN_FIELDS = ("repo", "tag", "asset", "sha256")
if __name__ == "__main__":
    unittest.main()
