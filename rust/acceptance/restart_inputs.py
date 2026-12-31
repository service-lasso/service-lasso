"""Linux restart proof: immutable real clients, positive reader control and actual peers."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import tarfile

TUI = "01723902247e449561c7e488fa9243c240c1b5b1"
CLI = "d0837fbeb16937f30cf5c91d7b7fbc34755a592a"
READER = "556058342d112866a3d0154f00b8bfd3f6a742e5"
OFFLINE_READER = "a3123ae698be3ea855ee0c16528e7aa604ffbaa7"
HISTORICAL_V2_READER = "e5b692cd59678a7b8df83ddbbfc018942aa12f1f"
EARLIER_V2_READER = "b7711a36cc3722fd56f4abb5d8201bf3f96bdac4"
STAGE = "candidate"
PHASES = {"restart_doctor_prepared", "doctor_prepared", "doctor_live_child",
          "restart_doctor_child_admitted", "restart_doctor_stopped", "restart_doctor_launch_intent"}
SOURCES = [
    ("service-lasso-tui", TUI, "rust/Cargo.toml", ["-p", "lasso-core", "--example", "restart_preview"], "examples/restart_preview"),
    ("service-lasso-cli", CLI, "rust/Cargo.toml", ["--bin", "service-lassoctl"], "service-lassoctl"),
    ("service-lasso", READER, "rust/core/Cargo.toml", ["--bins"], "lasso-native"),
    ("service-lasso", OFFLINE_READER, "rust/api/Cargo.toml", ["--bin", "lasso-gateway"], "lasso-gateway"),
    ("service-lasso", HISTORICAL_V2_READER, "rust/api/Cargo.toml", ["--bin", "lasso-gateway"], "lasso-gateway"),
    ("service-lasso", EARLIER_V2_READER, "rust/api/Cargo.toml", ["--bin", "lasso-gateway"], "lasso-gateway"),
]


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def candidate_identity(binary):
    result = {}
    for name in ("lasso-native", "lasso-gateway", "lasso-api", "lasso-process-custodian",
                 "lasso-process-fixture", "examples/update-http-fixture", "examples/restart-broker"):
        path = Path(binary) / name
        if not path.is_file() or path.is_symlink():
            raise ValueError("candidate binary unavailable")
        result[name] = digest(path)
    return result


def extract(archive, directory):
    with tarfile.open(archive) as source:
        for member in source:
            parts = Path(member.name).parts
            core_manifest = ((member.isdir() and parts in (("services",), ("services", "@localcert")))
                             or (member.isfile() and parts == ("services", "@localcert", "service.json")))
            if not (member.isfile() or member.isdir()) or (parts[:1] != ("rust",) and not core_manifest) or ".." in parts:
                raise ValueError("unexpected pinned source entry")
            source.extract(member, directory, filter="data")


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate proof key")
        result[key] = value
    return result


def decode(text):
    if len(text) > 262144:
        raise ValueError("oversized proof")
    return json.loads(text, object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid number")))


NATIVE_CASES = frozenset({
    "real_initial_configuration_runs_no_doctor_and_ordinary_launch_stays_refused",
    "initial_and_live_restarts_use_owned_preflight_and_committed_linkage",
    "block_warn_continue_and_timeout_have_truthful_native_outcomes",
    "invalid_configuration_and_revoked_original_authority_execute_nothing",
    "authority_expiry_crossing_preflight_cannot_stop_or_launch",
    "actual_workspace_capacity_refuses_restart_before_parent_or_child_effects",
    "native_stopped_control_rejects_unresolved_restart_custody",
    "broker_declared_service_is_refused_before_program_reads_or_effects",
    "revoked_at_stop_intent_retains_real_original_owner_without_replay",
    "revoked_at_doctor_launch_intent_refuses_process_effect",
})


class NativeRestartFailure(RuntimeError):
    def __init__(self, classification):
        super().__init__("native restart test failed")
        self.classification = classification


NATIVE_IGNORED_CASES = frozenset({
    "unchanged_reader_refuses_prepared_without_child_and_completed_before_writes",
    "restart_doctor_physical_kill_child",
    "physical_kill_boundaries_fail_closed_without_replay",
    "published_marker_refusal_preserves_native_recovery_files",
})


def native_failure(stdout):
    # Accept only one complete harness result block, before captured test output.
    unknown = {"category": "unknown", "cases": []}
    if not isinstance(stdout, str) or len(stdout) > 1_048_576:
        return unknown
    lines = stdout.splitlines()
    starts = [i for i, line in enumerate(lines) if re.fullmatch(r"running [0-9]+ tests?", line)]
    if not starts:
        return {"category": "build_or_runner", "cases": []}
    if len(starts) != 1:
        return unknown
    start = starts[0]
    expected = NATIVE_CASES | NATIVE_IGNORED_CASES
    if lines[start] != f"running {len(expected)} tests":
        return unknown
    block = lines[start + 1:start + 1 + len(expected)]
    if len(block) != len(expected) or lines[start + 1 + len(expected):start + 2 + len(expected)] != [""]:
        return unknown
    seen, failed = {}, []
    for line in block:
        match = re.fullmatch(r"test ([a-z_]+) \.\.\. (ok|FAILED|ignored)(?:, [^\r\n]{1,200})?", line)
        if not match:
            return unknown
        name, status = match.groups()
        if name not in expected or name in seen:
            return unknown
        if (name in NATIVE_IGNORED_CASES) != (status == "ignored"):
            return unknown
        seen[name] = status
        if status == "FAILED":
            failed.append(name)
    if set(seen) != expected or not failed:
        return unknown
    return {"category": "known_cases", "cases": sorted(failed)}


def run(args, root, env, *, native=False):
    try:
        result = subprocess.run(args, cwd=root, env=env, capture_output=True, text=True, timeout=900)
    except (OSError, subprocess.SubprocessError) as error:
        if native:
            category = "build_or_runner" if isinstance(error, OSError) else "unknown"
            raise NativeRestartFailure({"category": category, "cases": []}) from None
        raise
    if result.returncode:
        if native:
            raise NativeRestartFailure(native_failure(result.stdout))
        # Subprocess errors may contain private fixture material; retain only the stage externally.
        raise RuntimeError("restart subprocess refused: " + Path(str(args[0])).name + " " + " ".join(str(a) for a in args if str(a) in ("restart_doctor", "minimum_reader", "restart_doctor_range", "--ignored", "--nocapture")))
    return result.stdout


def build(root, base, descriptor):
    repository, revision, manifest, flags, name = descriptor
    work = Path(base) / (repository + "-" + revision[:8])
    work.mkdir(mode=0o700)
    local = Path(os.environ.get("LASSO_ACCEPTANCE_CORE_SOURCE", root)) if repository == "service-lasso" else Path(os.environ.get(
        "LASSO_ACCEPTANCE_" + ("TUI" if repository.endswith("-tui") else "CLI") + "_SOURCE",
        Path(root).parent / repository))
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GIT_NO_REPLACE_OBJECTS="1",
               CARGO_TARGET_DIR=str(work / "target"))
    if not local.is_dir() or subprocess.run(
            ["git", "cat-file", "-e", revision + "^{commit}"], cwd=local, env=env,
            stderr=subprocess.DEVNULL, timeout=30).returncode:
        local = work / "objects"
        subprocess.run(["git", "init", "--bare", local], env=env, check=True, timeout=30,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "fetch", "--depth=1", "--no-tags",
                        f"https://github.com/service-lasso/{repository}.git", revision],
                       cwd=local, env=env, check=True, timeout=180,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    archive = work / "source.tar"
    with archive.open("xb") as output:
        paths = ["rust"]
        if repository == "service-lasso":
            paths.append("services/@localcert/service.json")
        subprocess.run(["git", "archive", "--format=tar", revision, *paths],
                       cwd=local, env=env, stdout=output, check=True, timeout=90)
    extract(archive, work)
    example_hash = None
    if revision == TUI:
        example = Path(root) / "rust/acceptance/restart-preview.rs"
        target = work / "rust/crates/lasso-core/examples/restart_preview.rs"
        if target.exists():
            raise ValueError("unexpected existing qualification example")
        target.write_bytes(example.read_bytes())
        example_hash = digest(example)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", manifest, *flags],
                   cwd=work, env=env, check=True, timeout=900, stdout=sys.stderr)
    binary = work / "target/debug" / name
    if not binary.is_file() or binary.is_symlink():
        raise ValueError("missing pinned binary")
    return binary, {"repository": repository, "revision": revision,
                    "sha256": digest(binary), "qualificationExample": example_hash}


def receipt_lines(text, prefix):
    values = []
    for line in text.splitlines():
        before, separator, value = line.partition(prefix)
        if not separator:
            continue
        if before and not re.fullmatch(r"test [A-Za-z0-9_:]+ \.\.\. ", before):
            raise ValueError("invalid test harness prefix")
        values.append(decode(value))
    return values


def witnesses(text, prefix, physical):
    rows = receipt_lines(text, prefix)
    expected = {(phase, live) for phase in PHASES for live in (False, True)} if physical else {False, True}
    seen = set()
    for row in rows:
        if (not isinstance(row, dict) or type(row.get("initialLive" if physical else "completed")) is not bool
                or (physical and type(row.get("phase")) is not str)):
            raise ValueError("invalid witness type")
        key = (row.get("phase"), row.get("initialLive")) if physical else row.get("completed")
        if key in seen or key not in expected or any(row.get(k) is not True for k in
                ("previousControl", "minimumReaderFenced", "preservedBytes", "recoveryChecked")):
            raise ValueError("missing or duplicate reader witness")
        seen.add(key)
    if seen != expected:
        raise ValueError("incomplete reader witnesses")
    return len(rows)


def publication_witnesses(text):
    prefix = "restart_publication_case="
    rows = receipt_lines(text, prefix)
    phases = {"CandidateSynced", "JournalSynced", "CandidateRestaged", "Published", "Accepted", "Cleaned"}
    seen = set()
    for row in rows:
        if not isinstance(row, dict) or type(row.get("phase")) is not str:
            raise ValueError("invalid publication witness")
        phase = row["phase"]
        if phase not in phases or phase in seen:
            raise ValueError("duplicate publication witness")
        seen.add(phase)
        uncommitted = phase in ("CandidateSynced", "JournalSynced", "CandidateRestaged")
        allowed = phase == "CandidateSynced"
        expected = dict(phase=phase, previousControl=True, uncommitted=uncommitted,
                        oldReaderAllowed=allowed, beforeWritesFenced=not allowed,
                        newReaderRecoveryChecked=True, minimumAfterRecovery=1 if uncommitted else 2,
                        automaticEffects=0)
        if row != expected or any(type(row[k]) is not type(v) for k, v in expected.items()):
            raise ValueError("publication contract incomplete")
    if seen != phases:
        raise ValueError("publication cases incomplete")
    return len(rows)


def range_witnesses(text):
    rows = receipt_lines(text, "restart_range_case=")
    refusal = receipt_lines(text, "restart_range_refusal=")
    edits = receipt_lines(text, "restart_range_edit_refusal=")
    if len(rows) != 3 or {r.get("case") for r in rows} != {1, 2, 3}:
        raise ValueError("range cases incomplete")
    ports = {}
    for row in rows:
        if type(row.get("case")) is not int or type(row.get("selected")) is not int or not 1 <= row["selected"] <= 65535:
            raise ValueError("range case malformed")
        if row.get("fallback") is not (row["case"] != 3) or any(row.get(k) is not True for k in
                ("renderVerified", "healthy", "ownedPortVerified", "fleetAddressAbsent", "sourceUnchanged")):
            raise ValueError("range observation missing")
        ports[row["case"]] = row["selected"]
    if ports[1] != ports[2] or ports[3] != ports[1] + 1 or len(refusal) != 1:
        raise ValueError("range identity or refusal missing")
    receipt(json.dumps(refusal[0]), {"generatedRewriteRefused": True, "doctorInvocations": 1,
            "replacementLaunched": False, "sourceUnchanged": True, "priorRenderedBytesPreserved": True})
    if len(edits) != 1:
        raise ValueError("edited render refusal missing")
    receipt(json.dumps(edits[0]), {"originalOwnerRetained": True, "replacementLaunched": False,
            "doctorInvocations": 2, "deliberateEditPreserved": True, "sourceUnchanged": True})
    return len(rows)


def offline_witnesses(text):
    rows = receipt_lines(text, "restart_offline_case=")
    if len(rows) != 2 or {r.get("completed") for r in rows} != {False, True}:
        raise ValueError("offline cases incomplete")
    for row in rows:
        if type(row.get("completed")) is not bool or row.get("selectionAuthorized") is not False or any(row.get(k) is not True for k in
                ("previousControl", "minimumReaderFenced", "currentInspectorFenced", "custodyPreserved")):
            raise ValueError("offline proof missing")
    return len(rows)


def receipt(text, required):
    value = decode(text)
    if not isinstance(value, dict) or any(type(value.get(k)) is not type(v) or value[k] != v
                                           for k, v in required.items()):
        raise ValueError("missing restart evidence")
    return value


def offline_reader_inputs(built):
    if len(built) != len(SOURCES):
        raise ValueError("pinned reader inputs incomplete")
    values = {}
    for index, prefix, revision in [
        (3, "RESTART_PREVIOUS_OFFLINE_READER", OFFLINE_READER),
        (4, "RESTART_HISTORICAL_V2_READER", HISTORICAL_V2_READER),
        (5, "RESTART_EARLIER_V2_READER", EARLIER_V2_READER),
    ]:
        path, identity = built[index]
        if identity.get("revision") != revision:
            raise ValueError("pinned reader identity mismatch")
        values[prefix] = str(path)
        values[prefix + "_SHA256"] = identity["sha256"]
    return values


def execute(root, binary):
    global STAGE
    if sys.platform != "linux" or platform.machine().lower() not in ("x86_64", "amd64"):
        raise RuntimeError("restart proof host unqualified")
    root, binary = Path(root).resolve(), Path(binary).resolve()
    candidate = candidate_identity(binary)
    with tempfile.TemporaryDirectory(prefix="restart-consumers-") as directory:
        STAGE = "pinned-sources"
        built = [build(root, directory, source) for source in SOURCES]
        identities = [identity for _, identity in built]
        env = dict(os.environ, CARGO_TARGET_DIR=str(binary.parent),
                   RESTART_RUST_PREVIEW_PROBE=str(built[0][0]),
                   RESTART_RUST_PREVIEW_SHA256=identities[0]["sha256"], RESTART_RUST_CLIENT_SOURCE=TUI,
                   RESTART_CLI_PREVIEW_PROBE=str(built[1][0]),
                   RESTART_CLI_PREVIEW_SHA256=identities[1]["sha256"], RESTART_CLI_CLIENT_SOURCE=CLI,
                   RESTART_PREVIOUS_READER=str(built[2][0]), RESTART_PREVIOUS_READER_SHA256=identities[2]["sha256"])
        env.update(offline_reader_inputs(built))
        command = ["cargo", "test", "--locked", "--manifest-path", root / "rust/core/Cargo.toml",
                   "--test", "restart_doctor"]
        STAGE = "native"
        native = run(command, root, env, native=True)
        if "10 passed" not in native:
            raise ValueError("native restart tests missing")
        STAGE = "reader-and-crash"
        counts = []
        for name, prefix, physical in [
            ("unchanged_reader_refuses_prepared_without_child_and_completed_before_writes", "restart_schema_case=", False),
            ("physical_kill_boundaries_fail_closed_without_replay", "restart_reader_case=", True),
        ]:
            output = run([*command, name, "--", "--ignored", "--nocapture"], root, env)
            counts.append(witnesses(output, prefix, physical))
        run(["cargo", "test", "--locked", "--manifest-path", root / "rust/state/Cargo.toml", "--test", "minimum_reader"], root, env)
        STAGE = "publication"
        publication=run([*command,"published_marker_refusal_preserves_native_recovery_files","--","--ignored","--nocapture"],root,env)
        publication_count = publication_witnesses(publication)
        STAGE = "range"
        range_command = ["cargo", "test", "--locked", "--manifest-path", root / "rust/api/Cargo.toml", "--test", "restart_doctor_range"]
        ranged = run([*range_command, "--", "--nocapture"], root, env)
        range_count = range_witnesses(ranged)
        STAGE = "offline"
        offline = run([*range_command, "actual_offline_readers_preserve_prepared_and_completed_custody", "--", "--ignored", "--nocapture"], root, env)
        offline_count = offline_witnesses(offline)
        STAGE = "http-and-clients"
        http = receipt(run(["node", root / "rust/acceptance/restart-doctor-http.mjs", binary], root, env),
                       {"nativeRestart": True, "plainRestartPreserved": True, "initialStopped": True,
                        "liveReplacement": True, "readReplayReopen": True, "doctorInvocations": 4, "nativeShutdownSettled": True,
                        "sessionRevocation": True, "crossTargetRefused": True, "ordinaryStartRefused": True,
                        "publicCancellationAvailable": False, "referenceCompared": True, "actualClients": True, "brokerLossVerified": False})
        STAGE = "reference-histories"
        histories = receipt(run(["node", root / "rust/acceptance/restart-doctor-reference.mjs", binary], root, env),
                            {"ok": True, "generated": True, "referenceRestartHistories": [
                                "stopped-block", "stopped-warn", "stopped-continue", "stopped-timeout",
                                "live-block", "live-warn", "live-continue", "live-timeout"]})
        STAGE = "broker"
        peer = receipt(run(["node", root / "rust/acceptance/restart-doctor-broker.mjs", binary], root, env),
                       {"ok": True, "scope": "restart-doctor-real-broker-fences"})
        STAGE = "broker-boundaries"
        boundaries = receipt(run(["node", root / "rust/acceptance/restart-doctor-broker-boundaries.mjs", binary], root, env),
                             {"ok": True, "actualBrokerLostBeforeDoctor": True, "simultaneousActorAndBrokerLoss": True, "actualBrokerLostBeforeStop": True, "actualBrokerLostBeforeLaunch": True,
                              "committedFailedParent": True, "noReplacement": True,
                              "priorOwnerRetainedBeforeStop": True, "stoppedAfterStop": True,
                              "restoredPeerReopenWithoutEffects": True})
        STAGE = "identity"
        for (path, identity) in built:
            if digest(path) != identity["sha256"]:
                raise ValueError("pinned consumer changed during proof")
        if candidate_identity(binary) != candidate:
            raise ValueError("candidate changed during proof")
        return {"ok": True, "host": "linux-x64", "candidate": candidate, "sources": identities,
                "schemaCases": counts[0], "physicalCases": counts[1], "publishedRecoveryFence": True, "publicationCases": publication_count, "rangeCases": range_count, "offlineCases": offline_count,
                "http": http, "referenceHistories": histories, "broker": peer, "boundaries": boundaries,
                "clientExecutionClaimed": False, "uiAdoptionClaimed": False, "liveMigrationAuthorized": False}


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("expected candidate binary directory")
    try:
        print(json.dumps(execute(Path(__file__).resolve().parents[2], sys.argv[1])))
    except NativeRestartFailure as error:
        print(json.dumps({"ok": False, "error": "NativeRestartFailure", "stage": "native", "nativeFailure": error.classification}))
        raise SystemExit(1)
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, tarfile.TarError) as error:
        print(json.dumps({"ok": False, "error": type(error).__name__, "stage": STAGE}))
        raise SystemExit(1)
