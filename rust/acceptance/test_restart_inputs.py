"""Proof admission controls; these are not substitute runtime effects."""
import json
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import restart_inputs as proof


def row(phase, live):
    return {"phase": phase, "initialLive": live, "previousControl": True,
            "minimumReaderFenced": True, "preservedBytes": True, "recoveryChecked": True}


class Admission(unittest.TestCase):
    def test_pinned_core_manifest_extraction_is_narrow(self):
        import io
        import tarfile
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            def archive(name, entries):
                target = base / name
                with tarfile.open(target, "w") as out:
                    for path, data in entries:
                        item = tarfile.TarInfo(path)
                        item.size = len(data)
                        out.addfile(item, io.BytesIO(data))
                return target
            valid = archive("valid.tar", [("rust/Cargo.toml", b"rust"),
                ("services/@localcert/service.json", b"manifest")])
            destination = base / "accepted"
            destination.mkdir()
            proof.extract(valid, destination)
            self.assertEqual((destination / "services/@localcert/service.json").read_bytes(), b"manifest")
            for number, name in enumerate(["services/@localcert/other", "services/../outside"]):
                bad = archive(f"bad-{number}.tar", [(name, b"private")])
                destination = base / f"refused-{number}"
                destination.mkdir()
                with self.assertRaises(ValueError):
                    proof.extract(bad, destination)
                self.assertFalse((base / "outside").exists())

    def test_offline_readers_bind_distinct_pinned_revisions(self):
        built = [(f"/generated/{i}", {"revision": row[1], "sha256": str(i) * 64})
                 for i, row in enumerate(proof.SOURCES)]
        env = proof.offline_reader_inputs(built)
        for index, prefix in [(3, "RESTART_PREVIOUS_OFFLINE_READER"),
                              (4, "RESTART_HISTORICAL_V2_READER"),
                              (5, "RESTART_EARLIER_V2_READER")]:
            self.assertEqual(env[prefix], f"/generated/{index}")
            self.assertEqual(env[prefix + "_SHA256"], str(index) * 64)
        with self.assertRaises(ValueError):
            proof.offline_reader_inputs(built[:-1])
        built[4][1]["revision"] = proof.EARLIER_V2_READER
        with self.assertRaises(ValueError):
            proof.offline_reader_inputs(built)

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
        for phase in ["CandidateSynced", "JournalSynced", "CandidateRestaged", "Published", "Accepted", "Cleaned"]:
            uncommitted = phase in ("CandidateSynced", "JournalSynced", "CandidateRestaged")
            allowed = phase == "CandidateSynced"
            rows.append(dict(phase=phase, previousControl=True, uncommitted=uncommitted,
                             oldReaderAllowed=allowed, beforeWritesFenced=not allowed,
                             newReaderRecoveryChecked=True, minimumAfterRecovery=1 if uncommitted else 2,
                             automaticEffects=0))
        text = lambda items: "\n".join("restart_publication_case=" + json.dumps(x) for x in items)
        self.assertEqual(proof.publication_witnesses(text(rows)), 6)
        for bad in [rows[:-1], rows + [rows[0]], [{**rows[0], "beforeWritesFenced": True}, *rows[1:]],
                    [rows[0], {**rows[1], "minimumAfterRecovery": 2}, *rows[2:]],
                    [*rows[:-1], {**rows[-1], "automaticEffects": 1}]]:
            with self.assertRaises(ValueError):
                proof.publication_witnesses(text(bad))

    def test_serial_harness_prefix_is_supported_and_checked(self):
        line = 'test scope::name ... restart_schema_case=' + json.dumps(dict(completed=False,previousControl=True,minimumReaderFenced=True,preservedBytes=True,recoveryChecked=True))
        self.assertEqual(len(proof.receipt_lines(line, "restart_schema_case=")), 1)
        with self.assertRaises(ValueError):
            proof.receipt_lines('untrusted ' + line, "restart_schema_case=")

    def test_range_identity_and_refusal_cannot_be_omitted(self):
        rows=[dict(case=n, selected=4000 if n<3 else 4001, fallback=n<3,
                   renderVerified=True, healthy=True, ownedPortVerified=True,
                   fleetAddressAbsent=True, sourceUnchanged=True) for n in (1,2,3)]
        refused=dict(generatedRewriteRefused=True,doctorInvocations=1,replacementLaunched=False,
                     sourceUnchanged=True,priorRenderedBytesPreserved=True)
        edited=dict(originalOwnerRetained=True,replacementLaunched=False,doctorInvocations=2,
                    deliberateEditPreserved=True,sourceUnchanged=True)
        def text(items, refusal=refused, edit=edited):
            return "\n".join([*("restart_range_case="+json.dumps(r) for r in items),
                "restart_range_refusal="+json.dumps(refusal),"restart_range_edit_refusal="+json.dumps(edit)])
        self.assertEqual(proof.range_witnesses(text(rows)),3)
        for bad in [text(rows[:-1]),text(rows+[rows[0]]),
                    text([rows[0],{**rows[1],"selected":4002},rows[2]]),
                    text([{**rows[0],"healthy":False},*rows[1:]]),
                    text(rows,edit={**edited,"deliberateEditPreserved":False}),
                    text(rows,refusal={**refused,"replacementLaunched":True})]:
            with self.assertRaises(ValueError):proof.range_witnesses(bad)

    def test_offline_requires_positive_control_and_both_custody_states(self):
        rows=[dict(completed=v,previousControl=True,minimumReaderFenced=True,
                   currentInspectorFenced=True,custodyPreserved=True,selectionAuthorized=False)
              for v in (False,True)]
        text=lambda items:"\n".join("restart_offline_case="+json.dumps(r) for r in items)
        self.assertEqual(proof.offline_witnesses(text(rows)),2)
        for bad in [rows[:-1],rows+[rows[0]],[{**rows[0],"previousControl":False},rows[1]],
                    [{**rows[0],"completed":0},rows[1]],
                    [rows[0],{**rows[1],"selectionAuthorized":True}]]:
            with self.assertRaises(ValueError):proof.offline_witnesses(text(bad))

    def test_missing_client_or_reference_contract_cannot_pass(self):
        required = {"actualClients": True, "referenceCompared": True, "doctorInvocations": 3}
        self.assertEqual(proof.receipt(json.dumps(required), required), required)
        for value in [{}, {**required, "actualClients": False},
                      {**required, "referenceCompared": False}, {**required, "doctorInvocations": True}]:
            with self.assertRaises(ValueError):
                proof.receipt(json.dumps(value), required)

    def native_failure_output(self, failed):
        lines = ["running 14 tests"]
        for name in sorted(proof.NATIVE_CASES):
            lines.append(f"test {name} ... {'FAILED' if name in failed else 'ok'}")
        for name in sorted(proof.NATIVE_IGNORED_CASES):
            lines.append(f"test {name} ... ignored, requires explicit private fixture")
        return "\n".join(lines) + "\n\nfailures:\n"

    def test_native_failure_emits_only_bounded_closed_case_names(self):
        name = "native_stopped_control_rejects_unresolved_restart_custody"
        secret = "private-path-secret-2750"
        result = proof.native_failure(self.native_failure_output({name}) + secret)
        self.assertEqual(result, {"category": "known_cases", "cases": [name]})
        self.assertNotIn(secret, json.dumps(result))
        self.assertEqual(proof.native_failure(""), {"category": "build_or_runner", "cases": []})
        self.assertEqual(proof.native_failure("running 10 tests\ntest private_secret ... FAILED"),
                         {"category": "unknown", "cases": []})
        forged = "running 14 tests\n---- captured stdout ----\ntest " + name + " ... FAILED\n"
        self.assertEqual(proof.native_failure(forged), {"category": "unknown", "cases": []})
        self.assertEqual(proof.native_failure("x" * 1_048_577), {"category": "unknown", "cases": []})

    def test_native_nonzero_stays_failure_and_does_not_expose_subprocess_text(self):
        name = "native_stopped_control_rejects_unresolved_restart_custody"
        secret = "private-path-secret-2750"
        process = SimpleNamespace(returncode=1, stdout=self.native_failure_output({name}) + secret, stderr=secret)
        with patch.object(proof.subprocess, "run", return_value=process):
            with self.assertRaises(proof.NativeRestartFailure) as raised:
                proof.run(["cargo"], ".", {}, native=True)
        self.assertEqual(raised.exception.classification, {"category": "known_cases", "cases": [name]})
        self.assertNotIn(secret, str(raised.exception))
        self.assertNotIn(secret, json.dumps(raised.exception.classification))

    def test_native_runner_errors_remain_closed_failures(self):
        for error, category in [(OSError("private path"), "build_or_runner"),
                                (proof.subprocess.TimeoutExpired("private command", 900), "unknown")]:
            with patch.object(proof.subprocess, "run", side_effect=error):
                with self.assertRaises(proof.NativeRestartFailure) as raised:
                    proof.run(["cargo"], ".", {}, native=True)
            self.assertEqual(raised.exception.classification, {"category": category, "cases": []})
            self.assertNotIn("private", str(raised.exception))

    def test_rejects_ambiguous_or_oversized_receipt(self):
        for value in ['{"ok":true,"ok":false}', '{"n":NaN}', ' ' * 262145]:
            with self.assertRaises(ValueError):
                proof.decode(value)


if __name__ == "__main__":
    unittest.main()
