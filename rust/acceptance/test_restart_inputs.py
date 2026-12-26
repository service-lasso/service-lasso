"""Proof admission controls; these are not substitute runtime effects."""
import json
import unittest
import restart_inputs as proof


def row(phase, live):
    return {"phase": phase, "initialLive": live, "previousControl": True,
            "minimumReaderFenced": True, "preservedBytes": True, "recoveryChecked": True}


class Admission(unittest.TestCase):
    def test_requires_every_distinct_physical_case_and_positive_control(self):
        rows = [row(p, live) for p in proof.PHASES for live in (False, True)]
        text = lambda items: "\n".join("restart_reader_case=" + json.dumps(x) for x in items)
        self.assertEqual(proof.witnesses(text(rows), "restart_reader_case=", True), 12)
        for items in [rows[:-1], rows + [rows[0]], [{**rows[0], "previousControl": False}, *rows[1:]],
                      [{**rows[0], "initialLive": 0}, *rows[1:]]]:
            with self.assertRaises(ValueError):
                proof.witnesses(text(items), "restart_reader_case=", True)

    def test_publication_cases_distinguish_uncommitted_from_adoption(self):
        rows = []
        for phase in ["CandidateSynced", "JournalSynced", "Published", "Accepted", "Cleaned"]:
            uncommitted = phase in ("CandidateSynced", "JournalSynced")
            allowed = phase == "CandidateSynced"
            rows.append(dict(phase=phase, previousControl=True, uncommitted=uncommitted,
                             oldReaderAllowed=allowed, beforeWritesFenced=not allowed,
                             newReaderRecoveryChecked=True, minimumAfterRecovery=1 if uncommitted else 2,
                             automaticEffects=0))
        text = lambda items: "\n".join("restart_publication_case=" + json.dumps(x) for x in items)
        self.assertEqual(proof.publication_witnesses(text(rows)), 5)
        for bad in [rows[:-1], rows + [rows[0]], [{**rows[0], "beforeWritesFenced": True}, *rows[1:]],
                    [rows[0], {**rows[1], "minimumAfterRecovery": 2}, *rows[2:]],
                    [*rows[:-1], {**rows[-1], "automaticEffects": 1}]]:
            with self.assertRaises(ValueError):
                proof.publication_witnesses(text(bad))

    def test_missing_client_or_reference_contract_cannot_pass(self):
        required = {"actualClients": True, "referenceCompared": True, "doctorInvocations": 3}
        self.assertEqual(proof.receipt(json.dumps(required), required), required)
        for value in [{}, {**required, "actualClients": False},
                      {**required, "referenceCompared": False}, {**required, "doctorInvocations": True}]:
            with self.assertRaises(ValueError):
                proof.receipt(json.dumps(value), required)

    def test_rejects_ambiguous_or_oversized_receipt(self):
        for value in ['{"ok":true,"ok":false}', '{"n":NaN}', ' ' * 262145]:
            with self.assertRaises(ValueError):
                proof.decode(value)


if __name__ == "__main__":
    unittest.main()
