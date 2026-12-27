import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import browser_evidence as evidence


def encode(rows):
    return b"".join(json.dumps(row).encode() + b"\n" for row in rows)


class BrowserEvidence(unittest.TestCase):
    def test_closed_receipts(self):
        for name, rows in evidence.EXPECTED.items():
            raw = encode(rows)
            self.assertEqual(evidence.verify(name, raw, 0), len(rows))
            for bad in (b"", raw + raw, encode(rows[:-1]), raw + b"{}\n",
                        raw.replace(b'"ok": true', b'"ok": true, "ok": true', 1),
                        raw.replace(b'"ok": true', b'"ok": 1', 1),
                        raw.replace(b'"ok": true', b'"extra": true, "ok": true', 1),
                        raw.replace(b'"qualified": false', b'"qualified": true', 1),
                        b" " * 20000 + raw):
                with self.assertRaises(ValueError):
                    evidence.verify(name, bad, 0)
            with self.assertRaises(ValueError):
                evidence.verify(name, raw, 1)

    def test_missing_journeys(self):
        for name, rows in evidence.EXPECTED.items():
            for row in rows:
                for key in row:
                    edited = [{k: v for k, v in entry.items() if k != key}
                              if entry is row else entry for entry in rows]
                    with self.assertRaises(ValueError):
                        evidence.verify(name, encode(edited), 0)
        for name, field in (("browser", "pairedSecurityTransitions"), ("browser", "provisioned"),
                            ("public-discovery", "passed")):
            rows = [dict(row) for row in evidence.EXPECTED[name]]
            next(row for row in rows if field in row)[field] = True
            with self.assertRaises(ValueError):
                evidence.verify(name, encode(rows), 0)

    def test_binary_drift_and_empty_driver(self):
        name = "browser"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path in evidence.participants(name, root):
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(b"original")

            def changed(argv, cwd, evaluate):
                evidence.participants(name, root)[0].write_bytes(b"changed")
                return evaluate(encode(evidence.EXPECTED[name]), 0)

            for driver in (changed, lambda *_: {"ok": False}):
                with patch.object(evidence.receipts, "collect_receipt", driver):
                    with self.assertRaises(ValueError):
                        evidence.run(name, root, root)
