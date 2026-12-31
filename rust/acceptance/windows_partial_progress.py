"""Closed path-free installed journey checkpoints; never qualification."""
import hashlib
import json
import os
from pathlib import Path
import re

import installed_windows_candidate as candidate
import windows_signed_cargo_identity

REMAINING = ["installed-launcher-recovery-2769", "tui-disconnect-reconnect", "current-source-tui-packaging-384-387",
             "terminal-parity-388", "ordinary-clean-restart", "supervised-gateway-positive", "remaining-installed-matrix"]
BINDING_KEYS = {"host", "testSourceRevision", "runId", "runAttempt", "coreRevision", "cliRevision", "tuiRevision",
                "coreArchive", "cliArchive", "tuiArchive", "launcherImage", "gatewayImage", "workerImage",
                "cliImage", "tuiImage", "fixture", "clientBaselineSha256", "producer"}


def require(value):
    if not value:
        raise ValueError("partial receipt")


def validate(row, binding):
    require(type(row) is dict and set(row) == {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt",
            "coreRevision", "cliRevision", "tuiRevision", "coreArchive", "cliArchive", "tuiArchive", "launcherImage",
            "gatewayImage", "workerImage", "cliImage", "tuiImage", "fixture", "clientBaselineSha256", "coldInstalls", "baseline", "runs", "cli",
            "rest", "mcp", "workerReplacement", "oldGatewayExited", "priorJobEmpty", "retainedData",
            "clientCacheUnchanged", "clientCatalogUnchanged", "priorCommandCustody", "priorLocator", "plainReopen", "remaining", "producer"})
    require(row["qualified"] is False and row["host"] in ("win32-x64", "win32-arm64")
            and row["scope"] == row["host"] + "-installed-keyboard-partial")
    for key in ("testSourceRevision", "coreRevision", "cliRevision", "tuiRevision"):
        require(type(row[key]) is str and re.fullmatch(r"[0-9a-f]{40}", row[key]))
    for key in ("coreArchive", "cliArchive", "tuiArchive", "launcherImage", "gatewayImage", "workerImage", "cliImage", "tuiImage", "fixture", "clientBaselineSha256"):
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
    require(row["priorCommandCustody"] in ("not-observed", "exact-old-owner")
            and row["priorLocator"] in ("not-observed", "retained", "retired")
            and ((row["priorCommandCustody"] == "not-observed") == (row["priorLocator"] == "not-observed"))
            and row["plainReopen"] in ("not-observed", "refused-unchanged") and row["remaining"] == REMAINING)
    require(row["plainReopen"] != "refused-unchanged" or row["priorCommandCustody"] == "exact-old-owner")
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
                fixture=fixture, clientBaselineSha256=hashlib.sha256(
                    (Path(output) / "private-client-baseline.json").read_bytes()).hexdigest(), producer=producer.copy())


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
    if type(diagnostic) is not dict or set(diagnostic) != {"primary", "cleanup", "observation", "layout", "fixtureDisposition"}:
        return False
    primary, layout = diagnostic["primary"], diagnostic["layout"]
    relation = {"unset", "matches", "different", "relative", "unavailable"}
    valid_layout = (type(layout) is dict and set(layout) == {"inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv", "reportedParent", "physicalParent", "physicalShape", "testName", "cargoParent"}
                    and all(type(layout[key]) is str for key in layout if key != "physicalShape")
                    and type(layout["physicalShape"]) is list and len(layout["physicalShape"]) <= 8
                    and all(value in {"debug", "release", "deps", "build", "target", "incremental", ".fingerprint", "lasso-api", "test", "tests", "bin", "artifacts", "out", "windows_update", "lasso_api",
                        "native-triple", "hex", "named-hex", "other", "overflow"} for value in layout["physicalShape"] if type(value) is str)
                    and all(type(value) is str for value in layout["physicalShape"])
                    and all(layout[key] in relation for key in ("inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv"))
                    and layout["targetEnv"] == "matches" and layout["buildEnv"] == "matches"
                    and layout["reportedParent"] in {"expected-deps", "separate-build-layout", "other"}
                    and layout["testName"] in {"exact-test-name", "hashed-test-name", "other"}
                    and layout["physicalParent"] in {"target-debug-deps", "target-debug", "target-native-debug-deps", "target-native-debug", "target-native-release-deps", "target-other", "outside-target", "unavailable"}
                    and layout["cargoParent"] in {"same", "different", "unavailable"})
    observation = diagnostic["observation"]
    valid_observation = (type(observation) is dict and set(observation) == {"exit", "events", "panic", "result"}
        and all(type(observation[key]) is str for key in ("exit", "panic", "result"))
        and observation["exit"] in {"zero", "nonzero", "unavailable"}
        and type(observation["events"]) is list and len(observation["events"]) <= 20
        and all(type(value) is str for value in observation["events"])
        and set(observation["events"]) <= {"ready", "available", "activated", "recovered", "rolled_back", "invalid"}
        and observation["panic"] in {"event-unavailable", "shutdown-deadline", "fixture-cleanup", "multiple", "other-or-none", "unavailable"}
        and observation["result"] in {"one-pass", "one-failure", "other", "unavailable"})
    if not (valid_layout and valid_observation and type(primary) is dict and set(primary) == {"stage", "reason"}
            and type(primary["stage"]) is str and type(primary["reason"]) is str
            and diagnostic["fixtureDisposition"] == "ephemeral-not-exported"):
        return False
    if primary["stage"] == "build-binding":
        expected_parent = {"signed cargo parent unavailable": "unavailable", "signed expected directory unavailable": "unavailable",
                           "signed cargo directory divergence": "different", "signed cargo image unavailable": "same",
                           "signed target directory unavailable": "unavailable", "signed cargo parent outside target": "unavailable"}
        if type(primary["reason"]) is not str:
            return False
        if primary["reason"] in {"signed initial-custody refused", "signed cargo-location refused",
                                 "signed metadata refused", "signed target-identity refused",
                                 "signed fixture-build refused", "signed test-build refused",
                                 "signed artifact-selection refused"}:
            return (layout["cargoParent"] == "unavailable" and len(diagnostic["cleanup"]) == 2
                    and diagnostic["cleanup"][0] in {"no-prior-build-jobs", "prior-build-jobs-empty"}
                    and diagnostic["cleanup"][1] in {"no-job-created", "verified-job-empty", "abort-verified"}
                    and observation == dict(exit="unavailable", events=[], panic="other-or-none", result="other"))
        if primary["reason"] in {"signed preparation refused", "signed layout observation only"}:
            expected = layout["cargoParent"] in {"same", "different", "unavailable"}
        else:
            expected = primary["reason"] in expected_parent and layout["cargoParent"] == expected_parent[primary["reason"]]
        return (type(primary["reason"]) is str and expected
                and diagnostic["cleanup"] in (["no-job-created"], ["verified-build-jobs-empty-no-test"])
                and observation == dict(exit="unavailable", events=[], panic="other-or-none", result="other"))
    return (primary["stage"] == "test-execution" and primary["reason"] in {
                "signed native test", "signed update stage order", "changed signed image", "changed signed fixture",
                "signed cargo identity unavailable post", "signed cargo identity changed", "signed compile witness unavailable",
                "job images not observed", "job images still live", "test-timeout", "other"}
            and layout["cargoParent"] == "same" and windows_signed_cargo_identity.admitted_shape(layout) and layout["testName"] == "hashed-test-name"
            and diagnostic["cleanup"] in (["forced-job-cleanup"], ["abort-verified"], ["verified-job-empty"]))


def supervised(result, expected, keyboard):
    """Bind the supplemental direct-gateway result to locally reverified inputs."""
    validate(keyboard, expected)
    required = {"qualified", "scope", "oldJobEmpty", "oldJobDisposition", "stateFixture",
                "wrongOwnerRefusedUnchanged", "keyboardExactlyOnce", "retainedData", "exactReplayStable",
                "completedEffectUnchanged", "clientCacheUnchanged", "clientCatalogUnchanged",
                "cliReconnected", "retainedTerminalReconnect", "launcherRecoveryQualified"}
    require(type(result) is dict and set(result) == required and result["qualified"] is False
            and result["scope"] == expected["host"] + "-packaged-gateway-supervised-development"
            and result["oldJobDisposition"] == "disposed-after-gateway-exit"
            and type(result["stateFixture"]) is str and re.fullmatch(r"[0-9a-f]{64}", result["stateFixture"])
            and result["launcherRecoveryQualified"] is False)
    for key in ("oldJobEmpty", "wrongOwnerRefusedUnchanged", "keyboardExactlyOnce", "retainedData", "exactReplayStable",
                "completedEffectUnchanged", "clientCacheUnchanged", "clientCatalogUnchanged"):
        require(result[key] is True)
    require(type(result["retainedTerminalReconnect"]) is dict
            and result["retainedTerminalReconnect"] == dict(sameTerminal=True, observedLoss=True,
                freshReconnect=True, refreshKeySent=True, terminalRestored=True, columns=80, rows=24)
            and all(result["retainedTerminalReconnect"][key] is True for key in
                    ("sameTerminal", "observedLoss", "freshReconnect", "refreshKeySent", "terminalRestored"))
            and type(result["retainedTerminalReconnect"]["columns"]) is int
            and type(result["retainedTerminalReconnect"]["rows"]) is int)
    require(type(result["cliReconnected"]) is dict and set(result["cliReconnected"]) == {"launcher", "cli", "denied"}
            and result["cliReconnected"]["launcher"] == expected["launcherImage"]
            and result["cliReconnected"]["cli"] == expected["cliImage"]
            and result["cliReconnected"]["denied"] is False)
    return dict(qualified=False, scope=expected["host"] + "-independent-supervised-gateway",
                inputs=expected.copy(), result=result, remaining=[value for value in REMAINING
                                                                  if value != "supervised-gateway-positive"])


def allow_after_interrupted_failure(diagnostic):
    # Require the owner's exit, empty Job and joined reader before another fixture.
    return (type(diagnostic) is dict
            and set(diagnostic) == {"primary", "cleanup", "ownerExitCode", "stderrClass", "fixtureDisposition"}
            and type(diagnostic["primary"]) is dict and set(diagnostic["primary"]) == {"stage", "reason"}
            and diagnostic["primary"]["stage"] in {"preparation", "baseline-startup", "pre-interruption-effect", "activation", "crash", "reopen"}
            and diagnostic["primary"]["reason"] in {"update-eof", "update event frame", "update event deadline", "update endpoint",
                "update custodian ownership", "pre-interruption effect receipt", "pre-interruption effect", "held trial marker",
                "trial worker lifetime", "durable interrupted trial", "interrupted gateway exit", "trial did not remain interrupted",
                "interrupted event reader", "trial recovery state", "recovered endpoint", "replay capture", "replay identity",
                "recovered data or replay", "interruption fixture drift", "event-timeout", "json-invalid", "key-missing", "type-invalid", "os-error", "other"}
            and diagnostic["cleanup"] == ["owner-exit-nonzero"]
            and type(diagnostic["ownerExitCode"]) is int and diagnostic["ownerExitCode"] != 0
            and diagnostic["stderrClass"] == "not-captured" and diagnostic["fixtureDisposition"] == "ephemeral-not-exported")
