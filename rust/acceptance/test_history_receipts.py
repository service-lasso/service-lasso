import json
from pathlib import Path
import unittest
from unittest.mock import patch

import history_receipts as receipts


class HistoryReceipts(unittest.TestCase):
    @patch("history_receipts.subprocess.run")
    def test_opposite_receipt_or_weak_evidence_is_rejected(self, run):
        args = (Path("."), Path("current"), Path("."), Path("previous"))
        audited = dict(ok=True, history=True, restore=True, previousReader=False,
                       peerDenied=True, auditRefusedUnchanged=True, backups=4,
                       replay=True, diff=True, drift=True, stale=True, restart=True, qualified=False)
        run.return_value.stdout = json.dumps(audited).encode()
        self.assertEqual(receipts.execute("history-audited", *args), audited)
        self.assertFalse(receipts.execute("history-compatible", *args)["ok"])
        self.assertFalse(receipts.execute("history-audited", *args[:-1], args[1])["ok"])
        for change in [dict(replay=1), dict(backups=3), dict(peerDenied=False),
                       dict(auditRefusedUnchanged=False), dict(qualified=True), dict(extra="private")]:
            run.return_value.stdout = json.dumps({**audited, **change}).encode()
            self.assertFalse(receipts.execute("history-audited", *args)["ok"])
        for data in [b"{}", b"private", b" " * 4097, b'{"ok":false,' + json.dumps(audited).encode()[1:]]:
            run.return_value.stdout = data
            self.assertFalse(receipts.execute("history-audited", *args)["ok"])

    @patch("history_receipts.subprocess.run")
    def test_incomplete_reference(self, run):
        for name, expected in receipts.CASES.items():
            args = (name, Path("."), Path("current"), Path("."))
            run.return_value.stdout = json.dumps(dict(expected, ok=True, qualified=False)).encode()
            self.assertTrue(receipts.execute(*args)["ok"])
            run.return_value.stdout = b'{"ok":true}'
            self.assertFalse(receipts.execute(*args)["ok"])
