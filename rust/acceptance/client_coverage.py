"""Join only live native-profile consumers from the current controller invocation."""
from pathlib import Path

import admin_evidence
import embedding_evidence
import prior_schedule_reader
import subprocess
import suite_receipts

REQUIRED = {"Admin", "embedded", "channel-upgrade", "supported-host-matrix"}


def exact(actual, expected):
    return (isinstance(actual, dict) and actual == expected
            and all(type(actual[k]) is type(v) for k, v in expected.items()))


def verify_channel(value, identity):
    require = suite_receipts.require
    channel = value["channel"]
    stages = ("baseline", "trial-refused", "activated", "recovered", "recovered-again", "rolled-back")
    require(isinstance(channel, dict) and set(channel) == {
        "cliReads", "retainedPane", "closed", "identities", "stages"})
    require(channel["closed"] is True and channel["retainedPane"] is True
            and type(channel["cliReads"]) is int and channel["cliReads"] == len(stages))
    pins = {key: value["operators"][key]["binarySha256"] for key in ("@cli", "@tui")}
    require(len(set(pins.values())) == 2 and channel["identities"] == {**identity, **pins})
    rows = channel["stages"]
    require(isinstance(rows, list) and len(rows) == len(stages))
    last = 0
    for row, stage in zip(rows, stages):
        require(isinstance(row, list) and len(row) == 2 and row[0] == stage
                and type(row[1]) is int and row[1] > last)
        last = row[1]


class Consumers:
    def __init__(self, root, binary):
        self.root, self.binary = Path(root), Path(binary)
        self.here = self.root / "rust/acceptance"
        self.identity = None
        self.done = set()
        self.invalid = False

    def check(self):
        current = prior_schedule_reader.identities(self.binary)
        if self.identity is None:
            self.identity = current
        if current != self.identity:
            raise ValueError("changed native clients target")

    def run(self, name):
        try:
            self.check()
            if name == "catalog-admin":
                result = admin_evidence.execute(self.here / "admin.mjs", self.binary, self.root)
                expected = dict(ok=True, exitCode=0, launches=4, endpointChecks=4 * len(admin_evidence.ROUTES))
            elif name in ("embedded", "packed-embedding"):
                result = embedding_evidence.execute(self.root, self.binary, name)
                expected = dict(ok=True, exports=6, launches=3, revokedAfterRestart=2,
                                installed=name == "packed-embedding")
            else:
                raise ValueError("unknown consumer")
            self.check()
            if name in self.done:
                raise ValueError("duplicate consumer")
            if exact(result, expected):
                self.done.add(name)
                return expected
            return {"ok": False, "error": "invalidInstalledAdminEvidence" if name == "catalog-admin" else "invalidEmbeddingReceipt"}
        except (OSError, ValueError, subprocess.SubprocessError):
            self.invalid = True
            return {"ok": False, "error": "clientIdentityUnavailable"}

    def reconcile(self, value, report, blocked):
        self.check()
        gaps = value["remaining"]
        suite_receipts.require(not self.invalid and value.get("focused") is False
                               and all(isinstance(v, str) and v.strip() for v in gaps)
                               and len(gaps) == len(set(gaps)) and REQUIRED <= set(gaps)
                               and value["echo"]["binaries"] == self.identity)
        verify_channel(value, self.identity)
        covered = {"channel-upgrade"}
        if {"embedded", "packed-embedding"} <= self.done:
            covered.add("embedded")
        if "catalog-admin" in self.done:
            covered.add("Admin")
        report["evidencedConsumers"] = sorted(covered)
        blocked["remaining"] = len(gaps) - len(covered)

    def installed(self):
        try:
            self.check()
            return suite_receipts.execute("clients", self.here / "clients.mjs", self.binary,
                                          self.root, consumers=self)
        except (OSError, ValueError, subprocess.SubprocessError):
            return {"ok": False, "error": "clientIdentityUnavailable"}
