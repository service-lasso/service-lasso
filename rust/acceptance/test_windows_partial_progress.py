"""Closed installed-progress and generated-workspace negative controls."""
from copy import deepcopy
import json
import os
from pathlib import Path
import tempfile
import unittest

import installed_windows_candidate as candidate
import windows_partial_progress as progress
import windows_supervised_result as producer
import windows_workspace_snapshot as workspace


def sample():
    runs = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                 terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
    return dict(qualified=False, scope="win32-x64-installed-keyboard-partial", host="win32-x64",
                testSourceRevision="a" * 40, runId="12", runAttempt="1", coreRevision="b" * 40,
                cliRevision="c" * 40, tuiRevision="c" * 40, coreArchive="d" * 64, cliArchive="e" * 64,
                tuiArchive="f" * 64, launcherImage="1" * 64, gatewayImage="3" * 64, workerImage="4" * 64,
                cliImage="2" * 64, tuiImage="6" * 64, fixture="5" * 64, clientBaselineSha256="7" * 64,
                coldInstalls=2, baseline=runs[0].copy(), runs=runs,
                cli=[dict(launcher="1" * 64, cli="2" * 64, denied=x) for x in (False, True)],
                rest=["read", "denied"], mcp=["read", "denied"],
                workerReplacement=dict(oldWorkerExited=True, replacement=True, serviceContinuity=True,
                                       retainedTerminal=True, postRecoveryKeyboard=True),
                oldGatewayExited=True, priorJobEmpty=True, retainedData=True, clientCacheUnchanged=True,
                clientCatalogUnchanged=True, priorCommandCustody="not-observed", priorLocator="not-observed", plainReopen="not-observed",
                remaining=progress.REMAINING.copy(),
                producer={**candidate.PRODUCER, "materialization": "exact"})


def binding(row):
    return {key: row[key] for key in progress.BINDING_KEYS}


class Partial(unittest.TestCase):
    def test_closed_receipt_and_negative_mutations(self):
        row = sample()
        progress.validate(row, binding(row))
        changes = [lambda x: x.update(qualified=0), lambda x: x.update(plainReopen="success"),
                   lambda x: x.update(coreRevision="0" * 40), lambda x: x.update(cliImage="0" * 64),
                   lambda x: x.update(priorJobEmpty=1), lambda x: x.update(plainReopen="refused-unchanged"),
                   lambda x: x["runs"].pop(),
                   lambda x: x["workerReplacement"].update(oldWorkerExited=1),
                   lambda x: x["producer"].update(materialization="other"),
                   lambda x: x["remaining"].clear(), lambda x: x.update(privatePath="private")]
        for change in changes:
            altered = deepcopy(row)
            change(altered)
            with self.assertRaises(ValueError):
                progress.validate(altered, binding(row))
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "keyboard-progress.json"
            progress.write(output, row, binding(row))
            self.assertEqual(json.loads(output.read_bytes()), row)
            self.assertNotIn(tmp, output.read_text())

    def test_independent_cases_require_complete_process_exit(self):
        row = sample()
        diag = dict(primary=dict(stage="reopen", reason="reopen readiness eof"), cleanup=["owner-exit-nonzero"],
                    ownerExitCode=1, stderrClass="generic-refusal", fixtureDisposition="ephemeral-not-exported")
        self.assertTrue(progress.allow_independent_after_reopen(row, diag, binding(row)))
        for change in (lambda d: d["cleanup"].append("tree-exit-unconfirmed"),
                       lambda d: d.update(ownerExitCode=0), lambda d: d.update(stderrClass="other"),
                       lambda d: d["primary"].update(stage="startup")):
            changed = deepcopy(diag)
            change(changed)
            self.assertFalse(progress.allow_independent_after_reopen(row, changed, binding(row)))
        changed = deepcopy(row)
        changed["priorJobEmpty"] = False
        self.assertFalse(progress.allow_independent_after_reopen(changed, diag, binding(row)))
        signed = dict(primary=dict(stage="test-execution", reason="other"), cleanup=["forced-job-cleanup"],
                      observation=dict(exit="nonzero", events=[], panic="other-or-none", result="one-failure"),
                      layout=dict(inheritedTarget="different", inheritedBuild="unset", targetEnv="matches", buildEnv="matches",
                                         reportedParent="expected-deps", physicalParent="target-debug-deps", physicalShape=["debug", "deps"], testName="hashed-test-name", cargoParent="same"), fixtureDisposition="ephemeral-not-exported")
        self.assertTrue(progress.allow_after_signed_failure(signed))
        clean_failure = deepcopy(signed); clean_failure["cleanup"] = ["verified-job-empty"]
        self.assertTrue(progress.allow_after_signed_failure(clean_failure))
        clean_failure["cleanup"] = ["abort-verified"]
        self.assertTrue(progress.allow_after_signed_failure(clean_failure))
        signed["cleanup"].append("forced-cleanup-unconfirmed")
        self.assertFalse(progress.allow_after_signed_failure(signed))
        preflight = dict(primary=dict(stage="build-binding", reason="signed cargo directory divergence"),
                         cleanup=["no-job-created"], observation=dict(exit="unavailable", events=[],
                         panic="other-or-none", result="other"), layout=dict(inheritedTarget="different", inheritedBuild="unset", targetEnv="matches", buildEnv="matches",
                                                             reportedParent="other", physicalParent="target-other", physicalShape=["other"], testName="hashed-test-name", cargoParent="different"),
                         fixtureDisposition="ephemeral-not-exported")
        self.assertTrue(progress.allow_after_signed_failure(preflight))
        preflight["cleanup"] = []
        self.assertFalse(progress.allow_after_signed_failure(preflight))
        build = deepcopy(preflight)
        build["primary"]["reason"] = "signed test-build refused"
        build["layout"]["cargoParent"] = "unavailable"
        build["cleanup"] = ["prior-build-jobs-empty", "abort-verified"]
        self.assertTrue(progress.allow_after_signed_failure(build))
        build["cleanup"][1] = "unknown"
        self.assertFalse(progress.allow_after_signed_failure(build))
        interrupted = dict(primary=dict(stage="reopen", reason="other"), cleanup=["owner-exit-nonzero"],
                           ownerExitCode=1, stderrClass="not-captured", fixtureDisposition="ephemeral-not-exported")
        self.assertTrue(progress.allow_after_interrupted_failure(interrupted))
        interrupted["cleanup"].append("tree-exit-unconfirmed")
        self.assertFalse(progress.allow_after_interrupted_failure(interrupted))

    def test_supervised_receipt_is_closed_and_source_bound(self):
        row = sample(); expected = binding(row)
        result = producer.completed(row["host"], "b" * 64,
                                    dict(launcher=row["launcherImage"], cli=row["cliImage"], denied=False),
                                    dict(sameTerminal=True, observedLoss=True, freshReconnect=True,
                                         refreshKeySent=True, terminalRestored=True, columns=80, rows=24))
        receipt = progress.supervised(result, expected, row)
        self.assertNotIn("supervised-gateway-positive", receipt["remaining"])
        self.assertIn("installed-launcher-recovery-2769", receipt["remaining"])
        for change in (lambda x: x.update(launcherRecoveryQualified=True),
                       lambda x: x.update(oldJobDisposition="natural"),
                       lambda x: x.update(wrongOwnerRefusedUnchanged=1),
                       lambda x: x.update(exactReplayStable=False),
                       lambda x: x["retainedTerminalReconnect"].update(observedLoss=False),
                       lambda x: x["cliReconnected"].update(denied=0),
                       lambda x: x.update(privatePath="not-allowed")):
            altered = deepcopy(result); change(altered)
            with self.assertRaises(ValueError): progress.supervised(altered, expected, row)
        changed = deepcopy(row); changed["gatewayImage"] = "0" * 64
        with self.assertRaises(ValueError): progress.supervised(result, expected, changed)

    def test_prior_custody_requires_exact_old_owner_and_locator(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            state = root / ".service-lasso"
            state.mkdir()
            lock = state / "workspace-command.lock"
            locator = state / "native-instance.json"
            record = dict(pid=123, nonce="a" * 32, createdAt="1970-01-01T00:00:00.000Z",
                          nativeCustody="service-lasso.native-command.owner.v1", workspaceId="b" * 64)
            instance = dict(schemaVersion=1, workspaceId="b" * 64, servicesId="c" * 64,
                            instanceId="native-owner-" + "d" * 32, api="http://127.0.0.1:18080")
            lock.write_text(json.dumps(record)); locator.write_text(json.dumps(instance))
            observed = workspace.read_native_locator(root)
            self.assertEqual(workspace.prior_command_custody(root, 123, observed), "retained")
            locator.unlink()
            self.assertEqual(workspace.prior_command_custody(root, 123, observed), "retired")
            locator.write_text(json.dumps({**instance, "instanceId": "native-owner-" + "e" * 32}))
            with self.assertRaises(ValueError): workspace.prior_command_custody(root, 123, observed)
            locator.write_text(json.dumps(instance))
            for changed in ({**record, "pid": 124}, {**record, "nativeCustody": "pending"},
                            {**record, "workspaceId": "0" * 64}):
                lock.write_text(json.dumps(changed))
                with self.assertRaises(ValueError): workspace.prior_command_custody(root, 123, observed)
            lock.write_text(json.dumps(record))
            (state / "workspace-command.lock.recovery").write_bytes(b"pending")
            with self.assertRaises(ValueError): workspace.prior_command_custody(root, 123, observed)

    def test_snapshot_detects_changes_and_refuses_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            (root / "dir").mkdir()
            path = root / "dir/file"
            path.write_bytes(b"before")
            before = workspace.snapshot(root)
            self.assertEqual(before, workspace.snapshot(root))
            path.write_bytes(b"after")
            self.assertNotEqual(before, workspace.snapshot(root))
            if os.name != "nt":
                (root / "link").symlink_to(path)
                with self.assertRaises(ValueError):
                    workspace.snapshot(root)


if __name__ == "__main__":
    unittest.main()
