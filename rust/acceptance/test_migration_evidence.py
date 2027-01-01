"""Exercise independent trial dispositions without real workspace contents."""
import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest

import migration_evidence as evidence


class Trials(unittest.TestCase):
    def setUp(self):
        tree = tempfile.TemporaryDirectory()
        self.addCleanup(tree.cleanup)
        self.directory = Path(tree.name)
        self.files = [self.directory / (n + (".exe" if sys.platform == "win32" else ""))
                      for n in evidence.NAMES]
        for path in self.files:
            path.write_bytes(path.name.encode())
        import platform
        arch = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"
        self.good = dict(schemaVersion=evidence.VERSION, host=sys.platform, arch=arch,
                         binaries=evidence.binaries(self.directory), scenario="supported",
                         checks=evidence.COMMON + [evidence.SUPPORTED],
                         supportedSchemas=evidence.SCHEMAS, remainingCases=[evidence.LIVE])
        refusal = copy.deepcopy(self.good)
        refusal.update(scenario="refusal-only", checks=evidence.COMMON + [evidence.REFUSAL, evidence.REFUSAL_METADATA, evidence.REFERENCE_METADATA])
        self.good["unmappedTrial"] = refusal

    def test_live_adoption_is_separate(self):
        report = evidence.assess(self.good, 0, self.directory)
        self.assertTrue(report["ok"] and report["liveHandoverReserved"])
        self.assertFalse(evidence.assess(self.good, 1, self.directory)["ok"])

    def test_independent_gap_is_counted_without_leaking_text(self):
        for key in ("supported", "refusal-only"):
            row = copy.deepcopy(self.good)
            (row if key == "supported" else row["unmappedTrial"])["remainingCases"] = ["private"]
            report = evidence.assess(row, 0, self.directory)
            self.assertFalse(report["ok"])
            self.assertEqual(report["remainingCases"], 1)
            self.assertNotIn("private", json.dumps(report))

    def test_refuse_partial_duplicate_or_wrong_trial(self):
        for field, value in (("scenario", "supported"), ("checks", evidence.COMMON),
                             ("host", "other"), ("arch", "other"), ("ok", False),
                             ("remainingCases", None), ("remainingCases", ["x", "x"]),
                             ("supportedSchemas", []), ("binaries", {})):
            row = copy.deepcopy(self.good)
            row["unmappedTrial"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                evidence.assess(row, 0, self.directory)
        del self.good["unmappedTrial"]
        with self.assertRaises(KeyError):
            evidence.assess(self.good, 0, self.directory)

    def test_negative_dispositions_on_either_trial(self):
        for key, negative in (("qualified", False), ("failures", ["failed"]),
                              ("unsupported", [evidence.LIVE]), ("requiredRemainingIssues", {"issue": 1})):
            for nested in (True, False):
                row = copy.deepcopy(self.good)
                (row["unmappedTrial"] if nested else row)[key] = negative
                with self.subTest(key=key, nested=nested), self.assertRaises(ValueError):
                    evidence.assess(row, 0, self.directory)

    def test_matching_but_stale_binaries_cannot_qualify(self):
        self.files[0].write_bytes(b"replacement")
        with self.assertRaises(ValueError):
            evidence.assess(self.good, 0, self.directory)

    def test_each_named_observation_is_required(self):
        for nested in (True, False):
            trial = self.good["unmappedTrial"] if nested else self.good
            for case in trial["checks"]:
                row = copy.deepcopy(self.good)
                (row["unmappedTrial"] if nested else row)["checks"].remove(case)
                with self.subTest(case=case, nested=nested), self.assertRaises(ValueError):
                    evidence.assess(row, 0, self.directory)

    def test_reference_comparison_is_required_and_well_formed(self):
        for replacement in (None, '', 7, [evidence.REFERENCE_METADATA]):
            row = copy.deepcopy(self.good)
            checks = row['unmappedTrial']['checks']
            checks[checks.index(evidence.REFERENCE_METADATA)] = replacement
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                evidence.assess(row, 0, self.directory)
        row = copy.deepcopy(self.good)
        row['unmappedTrial']['checks'].append(evidence.REFERENCE_METADATA)
        with self.assertRaises(ValueError):
            evidence.assess(row, 0, self.directory)

    def test_receipt_wire_format(self):
        raw = json.dumps(self.good).encode()
        self.assertTrue(evidence.validate(raw, 0, self.directory)["ok"])
        for bad in (raw + b'!', raw + b' ' * 262144, b'\xff', b'{"scenario":"supported",' + raw[1:],
                    b'{"extra":NaN,' + raw[1:], b'{}'):
            self.assertEqual(evidence.validate(bad, 0, self.directory),
                             {"ok": False, "exitCode": 0, "error": "invalidMigrationReceipt"})


if __name__ == "__main__":
    unittest.main()
