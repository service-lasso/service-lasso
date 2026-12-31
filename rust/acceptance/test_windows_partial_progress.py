"""Closed installed-progress and generated-workspace negative controls."""
from copy import deepcopy
import json
import os
from pathlib import Path
import tempfile
import unittest

import installed_windows_candidate as candidate
import windows_partial_progress as progress
import windows_workspace_snapshot as workspace


def sample():
    runs = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                 terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
    return dict(qualified=False, scope="win32-x64-installed-keyboard-partial", host="win32-x64",
                testSourceRevision="a" * 40, runId="12", runAttempt="1", coreRevision="b" * 40,
                cliRevision="c" * 40, tuiRevision="c" * 40, coreArchive="d" * 64, cliArchive="e" * 64,
                tuiArchive="f" * 64, launcherImage="1" * 64, gatewayImage="3" * 64, workerImage="4" * 64,
                cliImage="2" * 64, tuiImage="6" * 64, fixture="5" * 64, coldInstalls=2, baseline=runs[0].copy(), runs=runs,
                cli=[dict(launcher="1" * 64, cli="2" * 64, denied=x) for x in (False, True)],
                rest=["read", "denied"], mcp=["read", "denied"],
                workerReplacement=dict(oldWorkerExited=True, replacement=True, serviceContinuity=True,
                                       retainedTerminal=True, postRecoveryKeyboard=True),
                oldGatewayExited=True, priorJobEmpty=True, retainedData=True, clientCacheUnchanged=True,
                clientCatalogUnchanged=True, plainReopen="not-observed", remaining=progress.REMAINING.copy(),
                producer={**candidate.PRODUCER, "materialization": "exact"})


def binding(row):
    return {key: row[key] for key in progress.BINDING_KEYS}


class Partial(unittest.TestCase):
    def test_closed_receipt_and_negative_mutations(self):
        row = sample()
        progress.validate(row, binding(row))
        changes = [lambda x: x.update(qualified=0), lambda x: x.update(plainReopen="success"),
                   lambda x: x.update(coreRevision="0" * 40), lambda x: x.update(cliImage="0" * 64),
                   lambda x: x.update(priorJobEmpty=1), lambda x: x["runs"].pop(),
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
                      fixtureDisposition="ephemeral-not-exported")
        self.assertTrue(progress.allow_after_signed_failure(signed))
        signed["cleanup"].append("forced-cleanup-unconfirmed")
        self.assertFalse(progress.allow_after_signed_failure(signed))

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
