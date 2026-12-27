"""Controller failure tests with no live processes or external state."""
import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import run


class ColdTarget(unittest.TestCase):
    def test_installed_localcert_receipt(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(run, "BIN", Path(tmp)), \
             patch.object(subprocess, "run") as invoke:
            for name in ("lasso-api", "lasso-gateway", "lasso-process-custodian"):
                (Path(tmp) / name).write_bytes(name.encode())
            pins = {name: run.hashlib.sha256(path.read_bytes()).hexdigest()
                    for name, path in [(name, run.ROOT / "services" / name / "service.json")
                                       for name in ("@localcert", "@java")] +
                    [(name, Path(tmp) / name) for name in ("lasso-gateway", "lasso-api", "lasso-process-custodian")]}
            pins.update(archive="08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46",
                        mkcert="6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52")
            expected = dict(qualified=False, suite="localcert-sdk", pins=pins, generatedStores=1,
                            files=5, postrestartReplay=True, stableSetupOperation=True, certificateReads=2, trustInstall=False)

            def encode(value):
                return (json.dumps(value, separators=(",", ":")) + "\n").encode()

            invoke.return_value.stdout = encode(expected)
            self.assertEqual(run.localcert_sdk("python"), expected)
            for bad in ({}, dict(expected, generatedStores=True), dict(expected, trustInstall=0),
                        dict(expected, pins=dict(pins, mkcert="wrong")), dict(expected, files=4),
                        {k:v for k,v in expected.items() if k != "stableSetupOperation"},
                        dict(expected, stableSetupOperation=1), dict(expected, stableSetupOperation=False),
                        dict(expected, certificateReads=1), dict(expected, certificateReads=True),
                        dict(expected, postrestartReplay=False), dict(expected, extra=True)):
                invoke.return_value.stdout = encode(bad)
                with self.assertRaises(ValueError):
                    run.localcert_sdk("python")

            def drift(*args, **kwargs):
                (Path(tmp) / "lasso-api").write_bytes(b"changed")
                return subprocess.CompletedProcess(args, 0, encode(expected))
            invoke.side_effect = drift
            with self.assertRaises(ValueError):
                run.localcert_sdk("python")

    def test_localcert_evidence(self):
        expected = dict(qualified=False, generatedStores=2, filesPerStore=5, repeatEffects=0)
        with tempfile.TemporaryDirectory() as tmp, patch.object(run, "BIN", Path(tmp)), \
             patch.object(run, "build"), patch.object(subprocess, "run") as invoke:
            example = Path(tmp) / "examples/localcert"
            example.parent.mkdir()
            example.write_bytes(b"example")
            (Path(tmp) / "lasso-process-custodian").write_bytes(b"custodian")
            for bad in ({}, dict(expected, qualified=0), dict(expected, repeatEffects=False),
                        dict(expected, generatedStores=1), dict(expected, extra="unexpected")):
                invoke.return_value.stdout = (json.dumps(bad) + "\n").encode()
                with self.assertRaises(ValueError):
                    run.localcert_setup("python")
            def drift(*args, **kwargs):
                example.write_bytes(b"changed")
                return subprocess.CompletedProcess(args, 0, (json.dumps(expected) + "\n").encode())
            invoke.side_effect = drift
            with self.assertRaises(ValueError):
                run.localcert_setup("python")

    def test_fixture_required_before_consumers(self):
        for scope in ("all", "contracts"):
            with patch.object(run.sys, "argv", ["run.py", "--scope", scope]), \
                 patch.object(run, "native"), patch.object(run, "state_fixture") as fixture, \
                 patch.object(run, "command", side_effect=StopIteration), \
                 patch.object(run.broker_trial, "BrokerTrial"):
                with self.assertRaises(StopIteration):
                    run.main()
                fixture.assert_called_once_with()

    def test_exact_host_fixture(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(run, "BIN", Path(tmp)), \
             patch.object(run, "build") as build:
            fixture = Path(tmp) / ("state-fixture" + run.EXE)
            with self.assertRaises(RuntimeError):
                run.state_fixture()
            build.assert_called_once_with("state", "--bin", "state-fixture")
            actual = Path(tmp) / "other"
            actual.write_bytes(b"fixture")
            actual.chmod(0o700)
            fixture.symlink_to(actual)
            with self.assertRaises(RuntimeError):
                run.state_fixture()
            fixture.unlink()
            actual.rename(fixture)
            run.state_fixture()


class ScheduleReaders(unittest.TestCase):
    @patch("run.history_receipts.execute", return_value={"ok": True})
    @patch("run.suite_receipts.execute")
    @patch("run.prior_schedule_reader.build", return_value=Path("/prior"))
    @patch("run.prior_schedule_reader.identities")
    def test_changed_and_identical_readers_block_both_receipts(self, ids, build, execute, history):
        prior, current, changed = ({"lasso-gateway": c * 64} for c in "abc")
        execute.return_value = {"ok": True}
        for values in ([prior, prior], [prior, current, prior, changed]):
            ids.side_effect = values
            results = {}
            run.scheduled_checks(results)
            for name in ("scheduled-api", "calendar-api", *run.history_receipts.READERS, "schedule-readers"):
                self.assertFalse(results[name]["ok"])

    @patch("run.prior_schedule_reader.build", side_effect=OSError("private-marker"))
    def test_missing_reader_never_falls_back(self, build):
        results = {}
        run.scheduled_checks(results)
        for name in run.history_receipts.READERS:
            self.assertFalse(results[name]["ok"])
        self.assertFalse(results["calendar-api"]["ok"])
        self.assertFalse(results["scheduled-api"]["ok"])
        self.assertNotIn("private-marker", json.dumps(results))


class Receipts(unittest.TestCase):
    def setUp(self):
        self.suite = "scheduled-api"
        self.good = {"suite": self.suite, "ok": True, "unsupported": [],
                     "passed": sorted(run.suite_receipts.REQUIRED[self.suite])}

    def check(self, receipt, code=0):
        raw = receipt if isinstance(receipt, bytes) else json.dumps(receipt).encode()
        return run.suite_receipts.assess(self.suite, raw, code, b"reference")

    def test_only_complete_evidence_with_successful_exit_qualifies(self):
        self.assertTrue(self.check(self.good)["ok"])
        self.assertFalse(self.check(self.good, 1)["ok"])
        for delta in (dict(focused=True), dict(qualified=False), dict(ok=1),
                      dict(suite="http"), dict(passed=[]), dict(passed=["other"]),
                      dict(passed=self.good["passed"] * 2), dict(unsupported=None),
                      dict(unsupported=["command"]), dict(remainingCases=["admin"])):
            self.assertFalse(self.check(dict(self.good, **delta))["ok"])
        del self.good["unsupported"]
        self.assertFalse(self.check(self.good)["ok"])

    def test_rejects_ambiguous_or_unbounded_output(self):
        valid = json.dumps(self.good).encode()
        for raw in (b"", b"null", b"[]", b"\xff", valid + valid,
                    b'{"ok":false,' + valid[1:], b'{"n":NaN,' + valid[1:],
                    valid + b" " * run.suite_receipts.LIMIT):
            self.assertFalse(self.check(raw)["ok"])

    def test_failures_are_counted_without_private_data(self):
        report = self.check(dict(self.good, unsupported=["private-marker"],
                                 raw="private-marker", failures=["private-marker"]), 1)
        self.assertEqual(report["blockers"], {"unsupported": 1, "failures": 1})
        self.assertEqual(report["exitCode"], 1)
        self.assertNotIn("private-marker", json.dumps(report))

    def test_calendar_reports_partial_evidence_and_requires_all_cases(self):
        self.suite = "calendar-api"
        row = dict(suite=self.suite, ok=True, qualified=False,
                   passed=sorted(run.suite_receipts.REQUIRED[self.suite]),
                   unsupported=["command", "handler", "payloadRef", "dagu",
                                "unknown-permissions"])
        report = self.check(row)
        self.assertFalse(report["ok"])
        self.assertEqual(report["passedCases"], 18)
        self.assertEqual(report["blockers"], {"unsupported": 5, "unqualified": True})
        self.assertNotIn("error", report)
        for case in row["passed"]:
            missing = dict(row, passed=[name for name in row["passed"] if name != case])
            self.assertEqual(self.check(missing)["blockers"]["missingCases"], 1)
        del row["unsupported"]
        self.assertEqual(self.check(row)["error"], "invalidReceipt")

    def test_http_continuity_does_not_erase_other_gaps_or_failure(self):
        gaps = ["subscription-streams", "reconnect-resumption", "updates"]
        row = dict(suite="http", ok=True, qualified=False, failures=[], outsideNativeProof=gaps,
                   passed=sorted(run.suite_receipts.REQUIRED["http"]),
                   referenceDigest=run.hashlib.sha256(b"reference").hexdigest())

        def assess(ok):
            return run.suite_receipts.assess("http", json.dumps(row).encode(), 1,
                                             b"reference", continuity_ok=ok)

        for bad in [False, None, 1, "yes"]:
            self.assertEqual(assess(bad)["blockers"]["outsideNativeProof"], 3)
        self.assertEqual(assess(True)["blockers"], {"outsideNativeProof": 1, "unqualified": True})
        gaps.pop()
        self.assertFalse(assess(True)["ok"])
        gaps.append(gaps[0])
        self.assertEqual(assess(True)["error"], "invalidReceipt")

    def test_http_inventory_binding(self):
        self.suite = "http"
        row = dict(suite="http", ok=True, qualified=True, failures=[], outsideNativeProof=[],
                   passed=sorted(run.suite_receipts.REQUIRED["http"]), referenceDigest="stale")
        self.assertFalse(self.check(row)["ok"])
        row["referenceDigest"] = run.hashlib.sha256(b"reference").hexdigest()
        self.assertTrue(self.check(row)["ok"])

    def test_client_reuse_and_provider_dispositions(self):
        self.suite = "clients"
        digest = "a" * 64
        row = dict(suite=self.suite, ok=True, remaining=[], reconnected=True, cliReads=6,
                   operators={key: dict(offline=True, sha256=digest, binarySha256=digest)
                              for key in ("@cli", "@tui")},
                   echo=dict(cold=dict(sha256=digest, reused=False),
                             warm=dict(sha256=digest, reused=True)))
        self.assertTrue(self.check(row)["ok"])
        row["echo"]["warm"]["sha256"] = "b" * 64
        self.assertFalse(self.check(row)["ok"])
        self.suite = "providers"
        row = dict(suite=self.suite, ok=True, runtimes=["@java", "@node", "@python"],
                   cases=sorted(run.suite_receipts.REQUIRED[self.suite]), requiredRemainingIssues={})
        self.assertTrue(self.check(row)["ok"])
        for malformed in (dict.fromkeys(row["runtimes"]), ["@java"] * 3):
            self.assertFalse(self.check(dict(row, runtimes=malformed))["ok"])
        row["requiredRemainingIssues"] = {"2268": "private-marker"}
        self.assertFalse(self.check(row)["ok"])
        self.assertNotIn("private-marker", json.dumps(self.check(row)))

    def test_operations_requires_explicit_disposition(self):
        self.suite = "operations"
        row = dict(suite=self.suite, ok=True, focused=False,
                   passed=sorted(run.suite_receipts.REQUIRED[self.suite]))
        self.assertFalse(self.check(row)["ok"])
        self.assertTrue(self.check(dict(row, remaining=[]))["ok"])

        complete = dict(row, remaining=[])
        for field in [dict(focused=True), dict(remaining=["pending-cancellation"]),
                      dict(passed=row["passed"][1:]), dict(passed=row["passed"] + row["passed"])]:
            self.assertFalse(self.check(dict(complete, **field))["ok"])

    def test_unconfirmed_termination_has_no_unbounded_wait(self):
        with patch.object(subprocess, "Popen") as start:
            driver = start.return_value
            driver.stdout = io.BytesIO(b"{}")
            driver.wait.side_effect = subprocess.TimeoutExpired("driver", 10)
            driver.poll.return_value = None
            with self.assertRaises(subprocess.TimeoutExpired):
                run.suite_receipts.execute(self.suite, Path("driver"), Path("."), Path("."))
            driver.kill.assert_called_once()
            self.assertEqual([call.kwargs for call in driver.wait.call_args_list],
                             [{"timeout": 10}, {"timeout": 10}])
            driver.__exit__.assert_not_called()

    def test_overflow_terminates_owned_noisy_driver(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            (path / "reference.json").write_text("{}")
            driver = path / "noisy.mjs"
            driver.write_text("process.stdout.write('X'.repeat(300000));"
                              "setTimeout(() => process.exit(0), 5000);")
            report = run.suite_receipts.execute(self.suite, driver, path, path)
            self.assertEqual(report["error"], "oversizedReceipt")
            self.assertNotEqual(report["exitCode"], 0)

    def test_actual_subprocess_with_unfinished_success_stays_red(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            (path / "reference.json").write_text("{}")
            driver = path / "scheduled-api.mjs"
            value = dict(self.good, unsupported=["command"])
            driver.write_text("console.log(JSON.stringify(" + json.dumps(value) + "));")
            report = run.suite_receipts.execute(self.suite, driver, path, path)
            self.assertFalse(report["ok"])
            self.assertEqual(report["blockers"], {"unsupported": 1})


class Coverage(unittest.TestCase):
    def test_only_successful_calls_count(self):
        ref = {"tools": {"a": "hash", "b": "hash"}, "resources": ["r"], "templates": ["t"]}
        receipt = {"ok": True, "evidence": {"tools": ["a"], "denied": ["b"], "resources": ["r"]}}
        self.assertEqual(run.missing(ref, {"mcp": receipt}),
                         {"tools": ["b"], "resources": [], "templates": ["t"]})
        receipt["ok"] = False
        self.assertEqual(run.missing(ref, {"mcp": receipt}), run.missing(ref, {}))
        self.assertEqual(run.missing(ref, {})["tools"], ["a", "b"])


class Disposition(unittest.TestCase):
    def test_telemetry_requires_private_peer_on_qualified_host(self):
        with patch.object(run, "command") as invoke:
            with patch.object(run.sys, "platform", "win32"), self.assertRaises(RuntimeError):
                run.broker_telemetry()
            invoke.assert_not_called()
            with patch.object(run.sys, "platform", "linux"):
                run.broker_telemetry()
            invoke.assert_called_once_with("node", "rust/api/tests/telemetry.mjs", run.BIN)


    def test_exact_requires_a_named_passing_case(self):
        for output in ["running 0 tests", "test other ... ok", "test required ... ignored"]:
            with patch.object(run.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, output)):
                with self.assertRaises(RuntimeError):
                    run.exact_case("core", "lifecycle", "required")


    def test_unconfirmed_shutdown_preserves_workspace(self):
        for timeout in (True, False):
            with self.subTest(timeout=timeout), tempfile.TemporaryDirectory() as root:
                base = Path(root)
                for name in ["lasso-api", "lasso-gateway", "lasso-process-custodian",
                             "lasso-process-fixture", "examples/acceptance"]:
                    binary = base / (name + run.EXE)
                    binary.parent.mkdir(exist_ok=True)
                    binary.touch()
                bundle = base / "proof"
                bundle.mkdir()
                receipt = bundle / "temp" / "receipt"

                def fault(args, **kwargs):
                    receipt.write_bytes(b"retained")
                    if timeout:
                        raise subprocess.TimeoutExpired(args, 120)
                    return subprocess.CompletedProcess(args, 1, json.dumps({
                        "ok": False, "passed": [], "failed": "shutdown"}))

                log = io.StringIO()
                with (patch.object(run, "BIN", base), patch.object(run, "build"),
                      patch.object(tempfile, "mkdtemp", return_value=str(bundle)),
                      patch.object(subprocess, "run", side_effect=fault),
                      contextlib.redirect_stderr(log),
                      self.assertRaises(subprocess.TimeoutExpired if timeout else RuntimeError)):
                    run.native()
                self.assertEqual(receipt.read_bytes(), b"retained")
                self.assertIn(str(bundle), log.getvalue())


if __name__ == "__main__":
    unittest.main()
