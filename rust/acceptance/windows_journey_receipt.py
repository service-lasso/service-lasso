"""Closed validation and mutation controls for one native development run."""
from copy import deepcopy
import hashlib
import json
import re
from pathlib import Path

import installed_windows_inputs as inputs
import installed_windows_candidate as candidate
import windows_signed_cargo_identity

REMAINING = ["remaining-cli-rest-mcp-tui-cases", "prior-current-prior-installed", "tui-disconnect-reconnect",
             "signed-channel-operator-continuity", "remaining-interruption-rollback-matrix", "four-host-single-candidate",
             "current-source-tui-packaging-384-387", "terminal-parity-388", "installed-launcher-recovery-2769"]


def require(value, reason):
    if not value:
        raise ValueError(reason)


def same(left, right):
    return json.dumps(left, sort_keys=True, separators=(",", ":")) == json.dumps(right, sort_keys=True, separators=(",", ":"))


def identity(pins, output, target, revisions):
    require(set(pins) == {"current", "prior"} and set(pins["current"]) == {"core", "cli", "tui"}
            and set(pins["prior"]) == {"core", "cli"}, "pin set")
    base = {"path", "sha256", "revision", "version"}
    require(set(pins["current"]["core"]) == base and set(pins["prior"]["core"]) == base
            and set(pins["prior"]["cli"]) == base and set(pins["current"]["cli"]) == base | {"binarySha256"}
            and set(pins["current"]["tui"]) == base | {"binarySha256", "classification", "target", "members"},
            "pin fields")
    tui_pin = pins["current"]["tui"]
    require(tui_pin["classification"] == "development-only" and tui_pin["target"] == target.replace("x64", "amd64")
            and tui_pin["members"] == ["service-lasso-tui.exe"], "TUI package identity")
    require({k: v["revision"] for k, v in pins["current"].items()}
            == {k: revisions[k] for k in ("core", "cli", "tui")}
            and {k: v["revision"] for k, v in pins["prior"].items()}
            == {k: revisions["before-" + k] for k in ("core", "cli")}, "pin revisions")
    for pair in pins.values():
        for role in ("core", "cli"):
            require(pair[role]["version"] == "0.1.0-dev." + pair[role]["revision"][:8 if role == "core" else 7],
                    "source-derived version")
    require(tui_pin["version"] == "0.1.0-dev." + tui_pin["revision"][:12], "TUI source-derived version")
    for role in ("core", "cli"):
        require(all(pins["current"][role][key] != pins["prior"][role][key]
                    for key in ("revision", "version", "sha256")), "mixed candidate pair")
    for label, pair in pins.items():
        for role, pin in pair.items():
            directory = output / (role if label == "current" else "before-" + role)
            require(Path(pin["path"]).parent.samefile(directory), "pin output directory")
    expected_hashes = {label: {k: v["sha256"] for k, v in pair.items()} for label, pair in pins.items()}
    launcher = worker = None
    for label, pair in pins.items():
        core = inputs.core({k: pair["core"][k] for k in ("path", "sha256", "revision", "version")}, target)
        if label == "current":
            launcher = core["service-lasso.exe"]
            worker = core["lasso-api.exe"]
        cli = {k: pair["cli"][k] for k in ("path", "sha256", "revision", "version")}
        actual_cli = inputs.client(cli, target, "cli")
        if "binarySha256" in pair["cli"]:
            require(actual_cli == pair["cli"]["binarySha256"], "CLI binary pin")
    tui = {k: pins["current"]["tui"][k] for k in ("path", "sha256", "revision", "version", "binarySha256")}
    inputs.client(tui, target, "tui")
    fixture = output / "drivers/debug/lasso-process-fixture.exe"
    with fixture.open("rb") as stream:
        binary = stream.read(inputs.LIMIT + 1)
    require(0 < len(binary) <= inputs.LIMIT, "fixture bounds")
    inputs.native(binary, target)
    return expected_hashes, hashlib.sha256(binary).hexdigest(), launcher, worker


def validate(row, pins, target, source, run_id, attempt, revisions, identity):
    require(type(row) is dict and set(row) == {"qualified", "scope", "host", "sources", "testSourceRevision",
            "runId", "runAttempt", "hashes", "coldInstalls", "keyboardReload", "signedUpdate", "interruptedUpdate", "remaining", "producer", "coreLinkerReceiptSha256"}, "receipt fields")
    require(row["qualified"] is False and row["scope"] == "windows-development-package-preflight"
            and row["testSourceRevision"] == source and row["runId"] == run_id and row["runAttempt"] == attempt
            and row["sources"] == revisions, "receipt identity")
    require(type(row["producer"]) is dict and set(row["producer"]) == set(candidate.PRODUCER) | {"materialization"}
            and row["producer"]["materialization"] in {"exact", "crlf-only"}
            and same({k: row["producer"][k] for k in candidate.PRODUCER}, candidate.PRODUCER), "producer identity")
    machine, triple = {"win32-x64": (0x8664, "x86_64-pc-windows-msvc"),
                       "win32-arm64": (0xAA64, "aarch64-pc-windows-msvc")}[target]
    require(same(row["host"], dict(target=target, processMachine=0, nativeMachine=machine, rustHost=triple)), "native host")
    require((row['coreLinkerReceiptSha256'] is None if target == 'win32-x64' else
             type(row['coreLinkerReceiptSha256']) is str and re.fullmatch(r'[0-9a-f]{64}', row['coreLinkerReceiptSha256'])),
            'Core linker receipt binding')
    expected_hashes, fixture_hash, launcher, worker, signed_files, interrupted_files = identity
    require(same(row["hashes"], expected_hashes), "archive binding")
    current = pins["current"]
    keyboard = row["keyboardReload"]
    require(type(keyboard) is dict and set(keyboard) == {"qualified", "scope", "baseline", "runs", "coreArchive", "tuiArchive",
            "fixture", "cli", "rest", "mcp", "recovery", "gatewayRecovery"}, "keyboard fields")
    require(keyboard["qualified"] is False and keyboard["scope"] == target + "-installed-keyboard-reload"
            and keyboard["coreArchive"] == current["core"]["sha256"]
            and keyboard["tuiArchive"] == current["tui"]["sha256"] and keyboard["fixture"] == fixture_hash,
            "keyboard identity")
    expected_runs = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                          terminalRestored=True, columns=c, rows=r) for c, r in ((80, 24), (120, 36))]
    expected_cli = [dict(launcher=launcher, cli=current["cli"]["binarySha256"], denied=denied) for denied in (False, True)]
    require(same(keyboard["baseline"], expected_runs[0]) and same(keyboard["runs"], expected_runs) and same(keyboard["cli"], expected_cli)
            and keyboard["rest"] == ["read", "denied"] and keyboard["mcp"] == ["read", "denied"]
            and same(keyboard["recovery"], dict(oldWorkerExited=True, replacement=True, serviceContinuity=True,
                                                retainedTerminal=True, postRecoveryKeyboard=True))
            and same(keyboard["gatewayRecovery"], dict(oldGatewayExited=True, priorJobEmpty=True, reopened=True,
                                                       retainedData=True, noReplay=True, clientCacheUnchanged=True, clientCatalogUnchanged=True,
                                                       cliReconnected=expected_cli[0])), "journey results")
    signed_result(row["signedUpdate"], current, target, fixture_hash, signed_files)
    interrupted_result(row["interruptedUpdate"], current, target, source, worker, interrupted_files)
    require(type(row["coldInstalls"]) is int and row["coldInstalls"] == 2
            and row["remaining"] == REMAINING, "remaining scope")


def signed_result(signed, current, target, fixture_hash, signed_files):
    fields = {"qualified", "scope", "source", "coreArchive", "testPath", "testSha256", "fixture",
              "cargoLayout", "recoveryFixture", "stages", "remaining"}
    require(type(signed) is dict and set(signed) in (fields, fields | {"signedFixture", "releaseProof"}), "signed evidence fields")
    require(signed["qualified"] is False and signed["scope"] == target + "-packaged-gateway-signed-update"
            and signed["source"] == current["core"]["revision"] and signed["coreArchive"] == current["core"]["sha256"]
            and signed["fixture"] == fixture_hash and signed["remaining"] == ["signed-channel-operator-continuity",
                "interrupted-upgrade", "worker-handle-custody"], "signed evidence identity")
    if "releaseProof" in signed:
        require(same(signed["releaseProof"], dict(builderJobEmpty=True, buildJobsEmpty=True, compilerInvocation=True,
                gatewayObserved=True, apiObserved=True, archiveBytesEqual=True, loadedImageSectionIdentity=False)),
                "signed release proof")
    layout = signed["cargoLayout"]
    require(type(layout) is dict and ("signedFixture" in signed) == (layout.get("physicalParent") == "target-native-release-deps"),
            "signed fixture profile")
    require(type(layout) is dict and set(layout) == {"inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv", "reportedParent", "physicalParent", "physicalShape", "testName", "cargoParent"}
            and all(type(layout[key]) is str for key in layout if key != "physicalShape")
            and windows_signed_cargo_identity.admitted_shape(layout)
            and all(layout[key] in {"unset", "matches", "different", "relative", "unavailable"}
                    for key in ("inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv"))
            and layout["targetEnv"] == "matches" and layout["buildEnv"] == "matches"
            and layout["reportedParent"] in {"expected-deps", "separate-build-layout", "other"}
            and layout["testName"] == "hashed-test-name"
            and layout["cargoParent"] == "same", "signed cargo layout")
    require(signed["stages"] == ["ready", "available", "activated", "available", "rolled_back", "available",
                                  "activated", "recovered", "recovered", "rolled_back"], "signed stages")
    file_fields = ("testPath", "testSha256", "recoveryFixture") + (("signedFixture",) if "signedFixture" in signed else ())
    require(same({k: signed[k] for k in file_fields}, signed_files), "signed fixture identity")


def interrupted_result(interrupted, current, target, source, worker, interrupted_files):
    require(type(interrupted) is dict and set(interrupted) == {"qualified", "scope", "coreArchive", "source",
            "testSource", "baseline", "candidate", "holdSource", "stateFixture", "trialRecorded", "candidateOwned",
            "priorJobEmpty", "baselineRestored", "retainedData", "noReplay", "remaining"}, "interruption fields")
    require(interrupted["qualified"] is False and interrupted["scope"] == target + "-packaged-gateway-interrupted-trial"
            and interrupted["coreArchive"] == current["core"]["sha256"] and interrupted["source"] == current["core"]["revision"]
            and interrupted["testSource"] == source and interrupted["baseline"] == worker
            and same({k: interrupted[k] for k in ("candidate", "holdSource", "stateFixture")}, interrupted_files)
            and interrupted["candidate"] != worker and interrupted["remaining"] == ["signed-channel-operator-continuity",
                "full-interruption-matrix"]
            and same({k: interrupted[k] for k in ("trialRecorded", "candidateOwned", "priorJobEmpty", "baselineRestored",
                                                  "retainedData", "noReplay")},
                     dict(trialRecorded=True, candidateOwned=True, priorJobEmpty=True, baselineRestored=True,
                          retainedData=True, noReplay=True)), "interruption evidence")


def signed_identity(signed, output, target):
    relative = signed["testPath"]
    release = "signedFixture" in signed
    prefix = "signed-fixture" if release else "drivers/debug/deps"
    require(type(relative) is str and re.fullmatch(re.escape(prefix) + r"/windows_update-[0-9a-f]{8,64}\.exe", relative),
            "signed test path")
    test = output.joinpath(*relative.split("/"))
    try:
        same_directory = test.parent.samefile(output / prefix)
    except OSError as error:
        code = getattr(error, "winerror", None)
        category = ({2: "not-found", 3: "not-found", 5: "denied", 32: "sharing", 123: "invalid", 267: "not-directory"}
                    .get(code, "other"))
        raise ValueError("signed test directory " + category) from None
    require(same_directory and not test.is_symlink(), "signed test path")
    recovery = output / ("signed-fixture/update-recovery-worker.exe" if release else "drivers/debug/update-recovery-worker.exe")
    paths = [(test, signed["testSha256"], "signed test image unavailable"),
             (recovery, signed["recoveryFixture"], "signed recovery image unavailable")]
    if release:
        paths.append((output / "signed-fixture/lasso-process-fixture.exe", signed["signedFixture"],
                      "signed process fixture unavailable"))
    for path, expected, unavailable in paths:
        try:
            with path.open("rb") as stream:
                binary = stream.read(inputs.LIMIT + 1)
        except OSError:
            raise ValueError(unavailable) from None
        require(0 < len(binary) <= inputs.LIMIT and hashlib.sha256(binary).hexdigest() == expected,
                "signed fixture identity")
        inputs.native(binary, target)
    fields = ("testPath", "testSha256", "recoveryFixture") + (("signedFixture",) if release else ())
    return {k: signed[k] for k in fields}


def interrupted_identity(interrupted, output, target):
    source = Path(__file__).with_name("fixtures") / "hold_update.rs"
    require(hashlib.sha256(source.read_bytes()).hexdigest() == interrupted["holdSource"], "hold source identity")
    for path, expected in ((output / "drivers/debug/hold-update.exe", interrupted["candidate"]),
                           (output / "drivers/debug/state-fixture.exe", interrupted["stateFixture"])):
        with path.open("rb") as stream:
            binary = stream.read(inputs.LIMIT + 1)
        require(0 < len(binary) <= inputs.LIMIT and hashlib.sha256(binary).hexdigest() == expected,
                "interruption fixture identity")
        inputs.native(binary, target)
    return {k: interrupted[k] for k in ("candidate", "holdSource", "stateFixture")}


def controls(row, pins, output, target, source, run_id, attempt, revisions):
    bound = (*identity(pins, output, target, revisions), signed_identity(row["signedUpdate"], output, target),
             interrupted_identity(row["interruptedUpdate"], output, target))
    validate(row, pins, target, source, run_id, attempt, revisions, bound)
    changes = [lambda x: x.update(qualified=0), lambda x: x.update(runId="0"),
               lambda x: x.update(coreLinkerReceiptSha256='invalid'),
               lambda x: x.update(testSourceRevision="0" * 40), lambda x: x["host"].update(target="other"),
               lambda x: x["host"].update(processMachine=0x8664), lambda x: x.pop("keyboardReload"),
               lambda x: x["hashes"]["current"].update(core=x["hashes"]["prior"]["core"]),
               lambda x: x["keyboardReload"].update(coreArchive="0" * 64),
               lambda x: x["keyboardReload"].update(tuiArchive="0" * 64),
               lambda x: x["keyboardReload"].update(fixture="0" * 64),
               lambda x: x["keyboardReload"]["runs"].pop(),
               lambda x: x["keyboardReload"]["runs"][0].update(nativeKeyboard=1),
               lambda x: x["keyboardReload"]["cli"][1].update(denied=False),
               lambda x: x["keyboardReload"]["rest"].pop(), lambda x: x["keyboardReload"]["mcp"].pop(),
               lambda x: x["keyboardReload"]["recovery"].update(oldWorkerExited=False),
               lambda x: x["keyboardReload"]["gatewayRecovery"].update(priorJobEmpty=False),
               lambda x: x["signedUpdate"].update(coreArchive="0" * 64),
               lambda x: x["signedUpdate"].update(testPath="other"),
               lambda x: x["signedUpdate"]["stages"].pop(),
               lambda x: x.pop("interruptedUpdate"),
               lambda x: x["interruptedUpdate"].update(priorJobEmpty=False),
               lambda x: x["interruptedUpdate"].update(candidate="0" * 64),
               lambda x: x["interruptedUpdate"].update(testSource="0" * 40),
               lambda x: x.update(coldInstalls=True), lambda x: x["producer"].update(scriptSha256="0" * 64),
               lambda x: x["producer"].update(tuiTree="0" * 40),
               lambda x: x["producer"].update(materialization="other"), lambda x: x["remaining"].clear()]
    for change in changes:
        altered = deepcopy(row)
        change(altered)
        try:
            validate(altered, pins, target, source, run_id, attempt, revisions, bound)
        except (KeyError, ValueError):
            continue
        raise ValueError("altered Windows receipt accepted")
    pin_changes = [lambda p: p["current"]["core"].update(revision=p["prior"]["core"]["revision"]),
                   lambda p: p["current"]["core"].update(sha256="0" * 64),
                   lambda p: p["current"]["tui"].update(target="win32-amd64" if target == "win32-arm64" else "win32-arm64"),
                   lambda p: p["current"]["tui"].update(extra=True)]
    for change in pin_changes:
        altered = deepcopy(pins)
        change(altered)
        try:
            identity(altered, output, target, revisions)
        except (KeyError, ValueError):
            continue
        raise ValueError("altered Windows pin set accepted")
    return len(changes) + len(pin_changes)
