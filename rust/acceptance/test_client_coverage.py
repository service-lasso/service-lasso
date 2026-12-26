import json
from pathlib import Path
import unittest
from unittest.mock import patch

import client_coverage as coverage
import suite_receipts


class ClientCoverage(unittest.TestCase):
    def setUp(self):
        self.ids = {key: c * 64 for key, c in zip(
            ["lasso-gateway", "lasso-api", "lasso-process-custodian"], "abc")}
        mock = patch("client_coverage.prior_schedule_reader.identities", return_value=self.ids)
        self.identities = mock.start()
        self.addCleanup(mock.stop)
        self.clients = coverage.Consumers(Path("."), Path("bin"))
        self.raw = dict(suite="clients", focused=False, ok=False, remaining=sorted(coverage.REQUIRED),
                        reconnected=True, cliReads=6,
                        operators={name: dict(offline=True, binarySha256=("e" if name == "@cli" else "f")*64, sha256="d"*64)
                                   for name in ("@cli", "@tui")},
                        echo=dict(binaries=self.ids, cold=dict(sha256="a"*64, reused=False),
                                  warm=dict(sha256="a"*64, reused=True)))

        self.raw["channel"] = dict(closed=True, retainedPane=True, cliReads=6,
            identities={**self.ids, "@cli": "e"*64, "@tui": "f"*64},
            stages=[[name, i] for i, name in enumerate(("baseline", "trial-refused", "activated",
                                                       "recovered", "recovered-again", "rolled-back"), 1)])

    def assess(self):
        return suite_receipts.assess("clients", json.dumps(self.raw).encode(), 1, b"", consumers=self.clients)

    @patch("client_coverage.embedding_evidence.execute")
    @patch("client_coverage.admin_evidence.execute")
    def test_exact_separate_consumers_only(self, admin, embedding):
        source = dict(ok=True, exports=6, launches=3, revokedAfterRestart=2, installed=False)
        embedding.return_value = source
        self.assertTrue(self.clients.run("embedded")["ok"])
        self.assertFalse(self.clients.run("packed-embedding")["ok"])
        self.assertEqual(self.assess()["blockers"]["remaining"], 3)
        embedding.return_value = dict(source, installed=True, launches=3.0)
        self.assertFalse(self.clients.run("packed-embedding")["ok"])
        embedding.return_value = dict(source, installed=True)
        self.assertTrue(self.clients.run("packed-embedding")["ok"])
        self.assertEqual(self.assess()["evidencedConsumers"], ["channel-upgrade", "embedded"])
        admin.return_value = dict(ok=True, exitCode=0, launches=4,
                                  endpointChecks=4*len(coverage.admin_evidence.ROUTES))
        self.assertTrue(self.clients.run("catalog-admin")["ok"])
        self.raw["remaining"].append("unknown-private-gap")
        report = self.assess()
        self.assertEqual(report["blockers"]["remaining"], 2)
        self.assertFalse(report["ok"])
        self.assertNotIn("unknown-private-gap", str(report))
        self.assertFalse(self.clients.run("catalog-admin")["ok"])
        self.assertEqual(self.assess()["error"], "invalidReceipt")

    def test_identity_or_named_gap_loss(self):
        self.clients.check()
        gaps = sorted(coverage.REQUIRED)
        for bad in [[], gaps[:-1], gaps + [gaps[0]], gaps + [None]]:
            self.raw["remaining"] = bad
            self.assertEqual(self.assess()["error"], "invalidReceipt")
        self.raw["remaining"] = gaps
        self.raw["echo"]["binaries"] = {}
        self.assertEqual(self.assess()["error"], "invalidReceipt")
        self.identities.return_value = dict(self.ids, other="d"*64)
        self.assertFalse(self.clients.installed()["ok"])

    def test_channel_requires_fresh_observations_and_exact_operators(self):
        good = self.raw.pop("channel")
        self.assertEqual(self.assess()["error"], "invalidReceipt")
        rows = good["stages"]
        for changes in [
            dict(closed=1), dict(retainedPane=False), dict(cliReads=6.0), dict(extra=True),
            dict(identities={**good["identities"], "@cli": "f"*64, "@tui": "e"*64}),
            dict(identities={**good["identities"], "lasso-api": "d"*64}),
            dict(stages=rows[:-1]), dict(stages=rows[::-1]), dict(stages=rows[:-1]+[rows[-2]]),
            dict(stages=[["baseline", True]]+rows[1:]),
            dict(stages=rows[:-1]+[["rolled-back", 5]]), dict(stages=[[]]*6)
        ]:
            self.raw["channel"] = dict(good, **changes)
            self.assertEqual(self.assess()["error"], "invalidReceipt")
        self.raw["channel"] = good
        self.assertEqual(self.assess()["evidencedConsumers"], ["channel-upgrade"])
        self.assertFalse(self.assess()["ok"])
