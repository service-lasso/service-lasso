import json
import unittest

import protected_snapshot as proof


class SnapshotEvidence(unittest.TestCase):
    def setUp(self):
        self.tools = {name: "a" * 64 for name in proof.TOOLS}
        self.modules = {name: "b" * 64 for name in proof.MODULES}
        self.node = "c" * 64
        self.data = dict(
            schemaVersion="service-lasso.protected-handover-evidence.v1",
            host="linux", arch="x64", focused=True, qualification=False,
            checks=proof.CHECKS.copy(), remainingGroups=proof.REMAINING.copy(),
            binaries=dict(self.tools, referenceBroker=proof.PEER), referenceModules=self.modules.copy(),
            referenceNode=dict(version='v22.0.0', sha256=self.node), preflight=dict(
                schemaVersion="service-lasso.protected-preflight.v1", memberCount=13,
                focused=True, qualification=False, custody="exclusive-native-lease",
                originals="read-only-verified", activeClaims=1, completedClaims=1,
                irreversibleReceipts=1))

    def result(self, code=0):
        return proof.assess(json.dumps(self.data).encode(), code, self.tools, self.modules, self.node)

    def test_snapshot_cannot_admit_handover(self):
        self.assertTrue(self.result()["ok"])
        self.assertFalse(self.result()["protectedHandover"])
        self.assertFalse(self.result(1)["ok"])
        for name, value in (("failures", ["private"]), ("qualification", True),
                            ("focused", False), ("remainingGroups", []), ("arch", "arm64"),
                            ("checks", proof.CHECKS + [proof.CHECKS[0]])):
            with self.subTest(name=name):
                self.setUp()
                self.data[name] = value
                self.assertFalse(self.result()["ok"])
                self.assertNotIn("private", str(self.result()))

    def test_arrays_and_closed_inner_records(self):
        for key in ("checks", "remainingGroups"):
            self.setUp()
            self.data[key] = dict.fromkeys(self.data[key], True)
            self.assertFalse(self.result()["ok"])
        for key in ("referenceNode", "preflight"):
            self.setUp()
            self.data[key]["extra"] = "private"
            self.assertFalse(self.result()["ok"])

    def test_each_witness_required(self):
        for name in proof.CHECKS:
            with self.subTest(witness=name):
                self.setUp()
                self.data["checks"].remove(name)
                self.assertFalse(self.result()["ok"])

    def test_inputs_and_claim_counts(self):
        for group, key in (("binaries", "lasso-api"), ("binaries", "referenceBroker"),
                           ("referenceNode", "sha256"), ("referenceModules", proof.MODULES[0]),
                           ("preflight", "irreversibleReceipts"), ("preflight", "completedClaims"),
                           ("preflight", "activeClaims"), ("preflight", "memberCount")):
            with self.subTest(field=key):
                self.setUp()
                self.data[group][key] = True
                self.assertFalse(self.result()["ok"])
