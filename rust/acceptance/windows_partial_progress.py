"""Closed path-free installed journey checkpoints; never qualification."""
import json
import os
from pathlib import Path
import re

import installed_windows_candidate as candidate

REMAINING = ["installed-launcher-recovery-2769", "tui-disconnect-reconnect", "current-source-tui-packaging-384-387",
             "terminal-parity-388", "ordinary-clean-restart", "supervised-gateway-positive", "remaining-installed-matrix"]
BINDING_KEYS = {"host", "testSourceRevision", "runId", "runAttempt", "coreRevision", "cliRevision", "tuiRevision",
                "coreArchive", "cliArchive", "tuiArchive", "launcherImage", "gatewayImage", "workerImage",
                "cliImage", "tuiImage", "fixture", "producer"}


def require(value):
    if not value:
        raise ValueError("partial receipt")


def validate(row, binding):
    require(type(row) is dict and set(row) == {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt",
            "coreRevision", "cliRevision", "tuiRevision", "coreArchive", "cliArchive", "tuiArchive", "launcherImage",
            "gatewayImage", "workerImage", "cliImage", "tuiImage", "fixture", "coldInstalls", "baseline", "runs", "cli",
            "rest", "mcp", "workerReplacement", "oldGatewayExited", "priorJobEmpty", "retainedData",
            "clientCacheUnchanged", "clientCatalogUnchanged", "plainReopen", "remaining", "producer"})
    require(row["qualified"] is False and row["host"] in ("win32-x64", "win32-arm64")
            and row["scope"] == row["host"] + "-installed-keyboard-partial")
    for key in ("testSourceRevision", "coreRevision", "cliRevision", "tuiRevision"):
        require(type(row[key]) is str and re.fullmatch(r"[0-9a-f]{40}", row[key]))
    for key in ("coreArchive", "cliArchive", "tuiArchive", "launcherImage", "gatewayImage", "workerImage", "cliImage", "tuiImage", "fixture"):
        require(type(row[key]) is str and re.fullmatch(r"[0-9a-f]{64}", row[key]))
    for key in ("runId", "runAttempt"):
        require(type(row[key]) is str and re.fullmatch(r"[1-9][0-9]*", row[key]))
    require(type(row["coldInstalls"]) is int and row["coldInstalls"] == 2)
    expected = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                     terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
    require(json.dumps(row["baseline"], sort_keys=True) == json.dumps(expected[0], sort_keys=True)
            and json.dumps(row["runs"], sort_keys=True) == json.dumps(expected, sort_keys=True))
    require(type(row["cli"]) is list and len(row["cli"]) == 2)
    for value, denied in zip(row["cli"], (False, True)):
        require(type(value) is dict and set(value) == {"launcher", "cli", "denied"}
                and value["denied"] is denied
                and all(type(value[k]) is str and re.fullmatch(r"[0-9a-f]{64}", value[k]) for k in ("launcher", "cli")))
    require(all(value["launcher"] == row["launcherImage"] and value["cli"] == row["cliImage"] for value in row["cli"]))
    require(row["rest"] == ["read", "denied"] and row["mcp"] == ["read", "denied"])
    require(type(row["workerReplacement"]) is dict and json.dumps(row["workerReplacement"], sort_keys=True) == json.dumps(dict(
        oldWorkerExited=True, replacement=True, serviceContinuity=True, retainedTerminal=True, postRecoveryKeyboard=True), sort_keys=True))
    for key in ("oldGatewayExited", "priorJobEmpty", "retainedData", "clientCacheUnchanged", "clientCatalogUnchanged"):
        require(row[key] is True)
    require(row["plainReopen"] in ("not-observed", "refused-unchanged") and row["remaining"] == REMAINING)
    require(type(row["producer"]) is dict and set(row["producer"]) == set(candidate.PRODUCER) | {"materialization"}
            and row["producer"]["materialization"] in {"exact", "crlf-only"}
            and all(row["producer"][key] == value for key, value in candidate.PRODUCER.items()))
    require(type(binding) is dict and set(binding) == BINDING_KEYS
            and all(key in row and json.dumps(row[key], sort_keys=True) == json.dumps(value, sort_keys=True)
                    for key, value in binding.items()))
    return row


def binding(pins, output, host, source, run_id, attempt, revisions, producer):
    import installed_windows_inputs as inputs
    import windows_journey_receipt as receipt
    _, fixture, launcher, worker = receipt.identity(pins, output, host, revisions)
    current = pins["current"]
    images = inputs.core(current["core"], host)
    return dict(host=host, testSourceRevision=source, runId=run_id, runAttempt=attempt,
                coreRevision=current["core"]["revision"], cliRevision=current["cli"]["revision"],
                tuiRevision=current["tui"]["revision"], coreArchive=current["core"]["sha256"],
                cliArchive=current["cli"]["sha256"], tuiArchive=current["tui"]["sha256"],
                launcherImage=launcher, gatewayImage=images["lasso-gateway.exe"], workerImage=worker,
                cliImage=current["cli"]["binarySha256"], tuiImage=current["tui"]["binarySha256"],
                fixture=fixture, producer=producer.copy())


def write(path, row, expected):
    validate(row, expected)
    path = Path(path)
    temp = path.with_suffix(".tmp")
    with temp.open("w", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":"))
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temp, path)
    require(json.loads(path.read_bytes()) == row)


def independent(kind, result, pins, output, host, source, run_id, attempt, revisions, producer):
    """Revalidate packaged images and emit a path-free independent result."""
    import windows_journey_receipt as receipt
    require(kind in ("signed-update", "interrupted-update"))
    require(host in ("win32-x64", "win32-arm64"))
    require(type(source) is str and re.fullmatch(r"[0-9a-f]{40}", source))
    require(all(type(value) is str and re.fullmatch(r"[1-9][0-9]*", value) for value in (run_id, attempt)))
    require(type(revisions) is dict and set(revisions) == {"core", "cli", "tui", "before-core", "before-cli", "tui-builder"}
            and all(type(value) is str and re.fullmatch(r"[0-9a-f]{40}", value) for value in revisions.values())
            and revisions["core"] == candidate.CORE and revisions["tui"] == candidate.TUI
            and revisions["tui-builder"] == candidate.BUILDER)
    require(type(producer) is dict and set(producer) == set(candidate.PRODUCER) | {"materialization"}
            and producer["materialization"] in {"exact", "crlf-only"}
            and all(producer[key] == value for key, value in candidate.PRODUCER.items()))
    _, fixture, _, worker = receipt.identity(pins, output, host, revisions)
    if kind == "signed-update":
        files = receipt.signed_identity(result, output, host)
        receipt.signed_result(result, pins["current"], host, fixture, files)
    else:
        files = receipt.interrupted_identity(result, output, host)
        receipt.interrupted_result(result, pins["current"], host, source, worker, files)
    return dict(qualified=False, scope=host + "-independent-" + kind, host=host,
                testSourceRevision=source, runId=run_id, runAttempt=attempt,
                sources=revisions.copy(), producer=producer.copy(), result=result, remaining=REMAINING.copy())


def write_independent(path, row):
    # `independent` validates the complete nested result and source binding.
    path = Path(path)
    temp = path.with_suffix(".tmp")
    with temp.open("w", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":"))
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temp, path)
    require(json.loads(path.read_bytes()) == row)


def allow_independent_after_reopen(row, diagnostic, expected):
    import windows_diagnostics
    try:
        validate(row, expected)
        require(type(diagnostic) is dict and diagnostic == windows_diagnostics.receipt(
            diagnostic["primary"], diagnostic["cleanup"], diagnostic["ownerExitCode"], diagnostic["stderrClass"]))
        require(diagnostic["primary"] == {"stage": "reopen", "reason": "reopen readiness eof"}
                and diagnostic["cleanup"] in (["owner-exit-nonzero"], ["owner-exit-nonzero", "snapshot-unconfirmed"],
                                               ["owner-exit-nonzero", "snapshot-changed"])
                and type(diagnostic["ownerExitCode"]) is int and diagnostic["ownerExitCode"] != 0
                and diagnostic["stderrClass"] == "generic-refusal")
        return True
    except (KeyError, TypeError, ValueError):
        return False


def allow_after_signed_failure(diagnostic):
    if type(diagnostic) is not dict or set(diagnostic) != {"primary", "cleanup", "fixtureDisposition"}:
        return False
    primary = diagnostic["primary"]
    allowed = {"signed native test", "signed update stage order", "changed signed image", "changed signed fixture",
               "test-timeout", "other"}
    return (type(primary) is dict and set(primary) == {"stage", "reason"} and primary["stage"] == "test-execution"
            and primary["reason"] in allowed and diagnostic["fixtureDisposition"] == "ephemeral-not-exported"
            and diagnostic["cleanup"] == ["forced-job-cleanup"])
