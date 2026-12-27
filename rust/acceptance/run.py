"""Unattended migration checks. Only the controller needs build tools."""
import argparse
import broker_trial
import hashlib
import importlib.util
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import provider_setup
import suite_receipts
import client_coverage
import continuity
import browser_evidence
import protected_snapshot
import store_binding
import history_receipts
import prior_schedule_reader
import client_inputs
import terminal_consumers
import restart_inputs

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "rust/api/target")).resolve()
BIN = TARGET / "debug"
EXE = ".exe" if os.name == "nt" else ""
STAGES = ["bootstrap", "authorization", "configuration", "start-replay",
          "mcp-discovery", "mcp-resources", "mcp-denials", "stop-audit", "drift", "cleanup"]


def command(*args, **kwargs):
    subprocess.run(args, cwd=ROOT, check=True, timeout=900, stdout=sys.stderr, **kwargs)


def exact_case(crate, suite, name, *, ignored=False):
    result = subprocess.run(
        ["cargo", "test", "--locked", "--manifest-path", f"rust/{crate}/Cargo.toml",
         "--test", suite, name, "--", "--exact", *(["--ignored"] if ignored else []), "--format", "pretty", "--color", "never"],
        cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)), check=True,
        timeout=900, text=True, stdout=subprocess.PIPE)
    if result.stdout.splitlines().count(f"test {name} ... ok") != 1:
        raise RuntimeError("required test receipt missing")
    return {"suite": suite, "test": name}


def readiness_turns():
    prefix = "config::readiness::tests::"
    names = ["owner_can_cancel_a_partial_response_without_a_detached_reader",
             "long_startup_yields_to_owner_between_probes"]
    result = subprocess.run(
        ["cargo", "test", "--locked", "--manifest-path", "rust/core/Cargo.toml",
         "--lib", prefix, "--", "--format", "pretty", "--color", "never"],
        cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)),
        check=True, timeout=120, text=True, stdout=subprocess.PIPE)
    for name in names:
        if result.stdout.splitlines().count(f"test {prefix}{name} ... ok") != 1:
            raise RuntimeError("readiness owner receipt missing")
    return {"tests": names}


def hook_phases():
    name = "runtime::hooks::tests::paired_hooks"
    result = subprocess.run(
        ["cargo", "test", "--locked", "--manifest-path", "rust/core/Cargo.toml",
         "--lib", name, "--", "--exact", "--ignored", "--format", "pretty", "--color", "never"],
        cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET), LASSO_HOOK_BIN=str(BIN)),
        check=True, timeout=900, text=True, stdout=subprocess.PIPE)
    if result.stdout.splitlines().count(f"test {name} ... ok") != 1:
        raise RuntimeError("paired phase receipt missing")
    return {"test": name}


def isolation_readback():
    def assess(raw, code):
        expected = {"policies": 19, "readbacks": 38, "closed": True}
        data = json.loads(raw.decode("utf-8"), object_pairs_hook=suite_receipts.unique)
        if code or not isinstance(data, dict) or data.keys() != expected.keys() or any(
                type(data[k]) is not type(v) or data[k] != v for k, v in expected.items()):
            raise ValueError("invalid policy readback")
        return data

    result = suite_receipts.collect_receipt(
        ["node", HERE / "isolation-policy.mjs", BIN], ROOT, assess)
    if result.get("closed") is not True:
        raise ValueError("missing policy readback")
    return result


def policy_cases(check):
    check("isolation-readback", isolation_readback)
    for suite, names in (
        ("lifecycle", (provider_setup.DECLARED, provider_setup.CANCEL)),
        ("lifecycle", ("unsupported_launch_requirements_block_before_dependency_effects",
                       "isolation_is_checked_before_dependency_launch",
                       "isolation_refusal_keeps_live_restart_target_and_dependency",
                       "owned_slow_http_rolls_back_on_exit_and_trickle",
                       "ordered_readiness_honors_required_retries_and_rolls_back_owned_children")),
        ("terminal", ("handle_is_bound_to_one_launch", "rejects_incompatible_terminal_before_launch",
                      "supervisor_loss_reacquires_pty_without_adopting_pid", "catalog_echo_terminal")),
    ):
        for name in names:
            check(f"policy-{name}", lambda group=suite, case=name: exact_case(
                "core", group, case, ignored=case == "catalog_echo_terminal"))


def build(crate, *targets):
    command("cargo", "build", "--locked", "--manifest-path", f"rust/{crate}/Cargo.toml",
            *targets, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)))


def localcert_setup(python):
    build("core", "--example", "localcert")
    program = BIN / "examples/localcert"
    custodian = BIN / "lasso-process-custodian"
    inputs = (program, custodian, ROOT / "services/@localcert/service.json")
    def identities():
        if any(not p.is_file() or p.is_symlink() for p in inputs):
            raise ValueError("bad localcert participant")
        return [hashlib.sha256(p.read_bytes()).digest() for p in inputs]
    before = identities()
    raw = subprocess.run([python, "-B", HERE / "localcert_setup.py", program], cwd=ROOT,
                         timeout=850, check=True, stdout=subprocess.PIPE).stdout
    expected = dict(qualified=False, generatedStores=2, filesPerStore=5, repeatEffects=0)
    if identities() != before or raw != (json.dumps(expected) + "\n").encode():
        raise ValueError("invalid localcert setup proof")
    return expected


def setup_participants():
    inputs = {name: ROOT / "services" / name / "service.json" for name in ("@localcert", "@java")}
    inputs.update({name: BIN / name for name in ("lasso-gateway", "lasso-api", "lasso-process-custodian")})

    if any(not path.is_file() or path.is_symlink() for path in inputs.values()):
        raise ValueError("bad installed localcert participant")
    return {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in inputs.items()}


def localcert_sdk(python):
    script = ROOT / "rust/api/tests/localcert.mjs"
    before = setup_participants()
    pins = dict(before, archive="08c9cd0ac2565721c5e4cc1fa4e6397adcc2205a1807c3c4ba0f7e14c9605e46",
                mkcert="6d31c65b03972c6dc4a14ab429f2928300518b26503f58723e532d1b0a3bbb52")
    expected = dict(qualified=False, suite="localcert-sdk", pins=pins, generatedStores=1,
                    files=5, postrestartReplay=True, stableSetupOperation=True, certificateReads=2, trustInstall=False)
    raw = subprocess.run(["node", script, BIN, python], cwd=ROOT, timeout=850, check=True,
                         stdout=subprocess.PIPE).stdout
    if setup_participants() != before or raw != (json.dumps(expected, separators=(",", ":")) + "\n").encode():
        raise ValueError("invalid installed localcert proof")
    return expected


def state_fixture():
    build("state", "--bin", "state-fixture")
    fixture = BIN / ("state-fixture" + EXE)
    if fixture.is_symlink() or not fixture.is_file() or not os.access(fixture, os.X_OK):
        raise RuntimeError("missing native state fixture")


def restart_doctor():
    # Candidate identity is an admission fence, not an implicit build step.
    # Both contracts and all reach this before the later full Core build.
    build("state", "--bins")
    build("process", "--bins")
    build("core", "--bins")
    build("api", "--bins", "--examples")
    return restart_inputs.execute(ROOT, BIN)


def native():
    build("process", "--bins")
    build("api", "--bins", "--examples")
    bundle = Path(tempfile.mkdtemp(prefix="lasso-proof-"))
    work = bundle / "temp"
    confirmed = True
    try:
        files = {}
        for name in ["lasso-gateway", "lasso-api", "lasso-process-custodian",
                     "lasso-process-fixture", "examples/acceptance"]:
            path = Path(shutil.copy2(BIN / (name + EXE), bundle))
            with path.open("rb") as stream:
                files[path.name] = hashlib.file_digest(stream, "sha256").hexdigest()
        work.mkdir()
        env = {key: os.environ[key] for key in ["SystemRoot"] if key in os.environ}
        env.update(PATH="", TEMP=str(work), TMPDIR=str(work), TMP=str(work))
        for fault in [False, True]:
            args = [bundle / ("acceptance" + EXE), bundle]
            if fault:
                args.append("--inject-failure")
            confirmed = False
            result = subprocess.run(args, cwd=bundle, env=env, capture_output=True, timeout=120)
            report = json.loads(result.stdout)
            expected = {"suite": "native", "ok": not fault,
                        "failed": "injected-after-start" if fault else None,
                        "passed": STAGES[:4] + ["cleanup"] if fault else STAGES}
            confirmed = "cleanup" in report.get("passed", []) and not any(work.iterdir())
            if result.returncode != int(fault) or report != expected or not confirmed:
                raise RuntimeError("native proof, injection or cleanup failed")
        return {"binaries": files, "cases": STAGES, "failureInjection": True}
    finally:
        if confirmed:
            shutil.rmtree(bundle)
        else:
            print(f"Unconfirmed native teardown. Retained evidence at {bundle}", file=sys.stderr)


def crypto_trial(script):
    if importlib.util.find_spec("cryptography"):
        command(sys.executable, "-B", script, BIN)
        return
    with tempfile.TemporaryDirectory(prefix="lasso-trial-") as directory:
        command(sys.executable, "-m", "venv", directory)
        python = Path(directory) / "bin/python"
        command(python, "-m", "pip", "install", "--only-binary=:all:", "cryptography==46.0.5")
        command(python, "-B", script, BIN)


def mcp():
    run = subprocess.run(["node", HERE / "mcp.mjs", BIN], cwd=ROOT, check=True,
                         timeout=180, stdout=subprocess.PIPE)
    evidence = json.loads(run.stdout)
    if not isinstance(evidence, dict) or set(evidence) != {"tools", "resources", "templates", "denied"}:
        raise ValueError("missing SDK receipt")
    for names in evidence.values():
        if (not isinstance(names, list) or not names or
                not all(isinstance(name, str) for name in names) or names != sorted(set(names))):
            raise ValueError("invalid SDK evidence")
    return evidence


def broker_telemetry():
    if not sys.platform.startswith("linux"):
        raise RuntimeError("private Broker telemetry peer unqualified on this host")
    command("node", "rust/api/tests/telemetry.mjs", BIN)


def missing(reference, results):
    # Only successful SDK journeys qualify. Never infer a call from discovery.
    receipt = results.get("mcp", {})
    evidence = receipt.get("evidence", {}) if receipt.get("ok") else {}
    return {key: sorted(set(reference[key]) - set(evidence.get(key, [])))
            for key in ["tools", "resources", "templates"]}


def scheduled_checks(results):
    """Only report the full suites with a pinned, independent previous reader."""
    names = ("scheduled-api","calendar-api")
    try:
        with tempfile.TemporaryDirectory(prefix="schedule-reader-") as temp:
            prior = prior_schedule_reader.build(ROOT, temp)
            pair = [prior_schedule_reader.identities(p) for p in (prior, BIN)]
            if pair[0]["lasso-gateway"] == pair[1]["lasso-gateway"]:
                raise ValueError("identical readers")
            for name in names:
                results[name] = suite_receipts.execute(
                    name, HERE / (name + ".mjs"), BIN, ROOT, prior, "--linked-actions", sys.executable)
            for name in history_receipts.READERS:
                results[name] = history_receipts.execute(name, HERE, BIN, ROOT, prior)
            if pair != [prior_schedule_reader.identities(p) for p in (prior, BIN)]:
                raise ValueError("reader changed")
            results["schedule-readers"] = {"ok":True, "priorRevision":prior_schedule_reader.REVISION,
                                           "prior":pair[0], "candidate":pair[1]}
    except (OSError, ValueError, subprocess.SubprocessError, prior_schedule_reader.tarfile.TarError) as exc:
        for name in (*names, *history_receipts.READERS, "schedule-readers"):
            results[name] = {"ok":False, "error":type(exc).__name__}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", choices=["native", "contracts", "all"], default="all")
    parser.add_argument("--prepared", action="store_true", help="reuse installed npm dependencies")
    args = parser.parse_args()
    results = {}

    def check(name, fn):
        try:
            evidence = fn()
            if trial and name in ("operator-profile", "broker-bootstrap", "browser", "operator-return"):
                trial.observe()
            results[name] = {"ok": True, "evidence": evidence}
        except (OSError, ValueError, subprocess.SubprocessError, RuntimeError) as exc:
            # Never mirror arbitrary response bodies or command environments.
            results[name] = {"ok": False, "error": type(exc).__name__}

    # A full Linux x64 run collects the same drivers once with fresh challenges.
    live_continuity = (args.scope == "all" and sys.platform == "linux"
                       and platform.machine().lower() in ("x86_64", "amd64"))
    trial = broker_trial.BrokerTrial() if live_continuity else None
    cache_args = trial.args if trial else ()
    check("native", native)
    if args.scope != "native":
        check("provider-workspace-build", state_fixture)
        if not args.prepared:
            check("npm", lambda: command("npm", "ci"))
        check("reference-build", lambda: command("npm", "run", "build"))
        check("inventory", lambda: command("node", HERE / "inventory.cjs"))
        check("ingress-viewer", lambda: command("node", HERE / "ingress.mjs", BIN))
        if sys.platform.startswith("linux"):
            check("owned-hook-phases", hook_phases)
            check("echo-listener-readiness", lambda: command(sys.executable, "-B", "rust/adoption/migration/test_echo_listener.py"))
            check("protected-setup-readiness", lambda: command("node", HERE / "setup.mjs", BIN))
            check("managed-update", lambda: command("node", HERE / "managed-update.mjs", BIN))
            check("managed-update-broker", lambda: command("node", HERE / "managed-update-broker.mjs", BIN))
            if not live_continuity:
                check("current-logs", lambda: command("node", HERE / "current-logs.mjs", BIN))

        consumers = client_coverage.Consumers(ROOT, BIN)
        results["embedded"] = consumers.run("embedded")
        check("mcp", mcp)
        check("update-http-fixture-build", lambda: build("api", "--example", "update-http-fixture"))
        check("update-http", lambda: command("node", HERE / "update-http.mjs", BIN))
        client_inputs.run_consumers(check, ROOT, BIN, dashboard=live_continuity)
        terminal_consumers.run(check, ROOT, BIN, timed=args.scope == "all")
        if sys.platform == "linux":
            check("restart-doctor", restart_doctor)
        if not live_continuity:
            check("resume", lambda: command("node", HERE / "resume.mjs", BIN))

        check("broker", lambda: command("node", "rust/api/tests/management.mjs", BIN))
        if args.scope == "all" or sys.platform.startswith("linux"):
            check("broker-telemetry", broker_telemetry)
        check("lifecycle-audit-http", lambda: command("node", HERE / "audit-http.mjs", BIN))
        check("dependency-http", lambda: command("node", HERE / "dependency-http.mjs", BIN))
        check("managed-http-health", lambda: command("node", HERE / "dependency-http.mjs", BIN, "--managed-http"))
    if args.scope == "all":
        results["packed-embedding"] = consumers.run("packed-embedding")
        check("core-build", lambda: build("core", "--bins", "--examples"))
        if live_continuity:
            policy_cases(check)
        check("operator-profile", lambda: command("node", HERE / "operator-profile.mjs", BIN, *cache_args))
        for name in history_receipts.CASES:
            results[name] = history_receipts.execute(name, HERE, BIN, ROOT)
        for suite in ("config", "service-reload", "removal", "action-forms",
                      "operator-meta", "operator-patch", "dashboard-reads",
                      "metrics-live", "diagnostics-bundle", "inbox-reviews", "queue-reviews", "dagu"):
            check(suite, lambda name=suite: command("node", HERE / (name + ".mjs"), BIN))
        if sys.platform == "linux":
            for suite in ("doctor-broker", "broker-effects", "readiness-enrolled", "diagnostics-reference"):
                check(suite, lambda name=suite: command("node", HERE / (name + ".mjs"), BIN))
            check("readiness-enrollment-withdrawal", lambda: command(
                "node", HERE / "readiness-enrolled.mjs", BIN, "--held-worker"))
            for case in ("direct_stdin", "session_fleet"):
                check(case, lambda name=case: command(
                    sys.executable, "-B", ROOT / "rust/api/tests" / (name + ".py"), BIN))
        core_tests = ROOT / "rust/core/tests"
        runtime = BIN / ("lasso-native" + EXE)
        check("provider-commandline", lambda: command(
            "node", core_tests / "commandline.mjs", BIN / "examples" / ("commandline" + EXE),
            BIN / "examples" / ("endpoints" + EXE)))
        check("native-lockfile", lambda: command("node", core_tests / "reference.mjs", runtime))
        check("inbox-counts", lambda: command(
            "node", core_tests / "inbox-counts.mjs", BIN / "examples" / ("inbox-counts" + EXE)))
        check("provider-aliases", lambda: command("node", core_tests / "provider-aliases.mjs"))
        check("readiness-turns", readiness_turns)
        check("udp-readiness",lambda: command("node",core_tests / "udp-readiness.mjs",runtime))
        check("runtime-readiness", lambda: command("node", core_tests / "readiness.mjs", runtime))
        if sys.platform == "linux":
            check("broker-bootstrap", lambda: command("node", HERE / "broker-bootstrap.mjs", BIN, *cache_args))
            check("broker-consumer", lambda: command(
                "node", HERE / "broker-consumer.mjs", BIN, "--focused"))
        check("public-discovery", lambda: browser_evidence.run("public-discovery", ROOT, BIN))
        check("browser", lambda: browser_evidence.run("browser", ROOT, BIN, *cache_args))
        if sys.platform == "linux" and platform.machine().lower() in ("x86_64", "amd64"):
            if not live_continuity:
                check("broker-event-pages", lambda: command("node", "rust/api/tests/events.mjs", BIN))
        if not live_continuity:
            check("mcp-http-continuity", lambda: command("node", HERE / "http-continuity.mjs", BIN))
        check("mcp-provider-edges", lambda: command("node", "rust/api/tests/provider-edges.mjs", BIN))
        check("mcp-stdio", lambda: command("node", "rust/api/tests/stdio.mjs", BIN))
        check("supervised-http", lambda: command(sys.executable, "-B", "rust/api/tests/supervised_http.py", BIN))
        check("command-terminal", lambda: command(sys.executable, "-B", "rust/api/tests/commands.py", BIN))
        results["catalog-admin"] = consumers.run("catalog-admin")
        check("workflow-scheduling", lambda: command(
            "cargo", "test", "--locked", "--manifest-path", "rust/workflows/Cargo.toml",
            "--test", "automation", "--test", "calendar", "--test", "policies",
            "--test", "ledger_versions", env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET))))
        check("receipt-retention", lambda: exact_case(
            "core", "lifecycle", "retirement_rejects_ambiguous_effects_and_corrupt_committed_history"))
        check("retired-replay", lambda: exact_case(
            "api", "gateway", "native_gateway_ownership_authorization_and_replay"))
        check("migration-build", lambda: build("adoption/migration", "--bins"))
        if sys.platform.startswith("linux"):
            check("sealed-history-return", lambda: command(
                "node", ROOT / "rust/adoption/migration/run.mjs", BIN, "refusal-only", "--sealed"))
            check("openobserve-integrity", lambda: exact_case(
                "adoption/migration", "observe_integrity", "damaged_sqlite_never_publishes_a_destination"))
            check("configuration-return", lambda: command("node", ROOT / "rust/adoption/migration/config-return.mjs", BIN))
            check("protected-build", lambda: build("adoption/protected", "--bins"))
            check("protected-snapshot", lambda: protected_snapshot.execute(ROOT, BIN))
            for case in ("late_failure_keeps_prior_owner_and_only_commits_a_complete_stack",
                         "lost_configuration_is_not_materialized",
                         "physical_kill_does_not_adopt_partial_desired_roots"):
                check(f"prepared-{case}", lambda name=case: exact_case(
                    "core", "prepared_checkout", name))
            check("autostart-stop", lambda: exact_case(
                "api", "gateway_startup", "stop_during_autostart_never_announces_ready"))
            check("recovery-stop", lambda: exact_case(
                "api", "gateway_startup", "interrupted_desired_recovery_stops_before_ready"))
            check("readiness-stop", lambda: command("node", HERE / "readiness-stop.mjs", BIN))
            check("prepared-supervisor", lambda: command("node", HERE / "prepared-supervisor.mjs", BIN))
            check("operator-return", lambda: command("node", HERE / "operator-return.mjs", BIN, *cache_args))
        if trial:
            check("broker-cache", lambda: trial.finish(results))
            if not results["broker-cache"]["ok"]:
                print("Retained generated Broker trial", trial.root, file=sys.stderr)
        check("store-acquisition", lambda: build("catalog", "--example", "migration_store"))
        try:
            if not importlib.util.find_spec("cryptography"):
                with tempfile.TemporaryDirectory(prefix="lasso-localcert-") as directory:
                    command(sys.executable, "-m", "venv", directory)
                    python = Path(directory) / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
                    command(python, "-m", "pip", "install", "--only-binary=:all:", "cryptography==46.0.5")
                    if live_continuity:
                        check("localcert-generation", lambda: localcert_setup(python))
                        check("localcert-sdk", lambda: localcert_sdk(python))
                    results.update(store_binding.execute(ROOT, BIN, python))
            else:
                if live_continuity:
                    check("localcert-generation", lambda: localcert_setup(sys.executable))
                    check("localcert-sdk", lambda: localcert_sdk(sys.executable))
                results.update(store_binding.execute(ROOT, BIN))
        except (OSError, subprocess.SubprocessError) as exc:
            results["store-binding"] = {"ok": False, "error": type(exc).__name__}
        check("portable-rollback", lambda: command("node", "rust/adoption/portable.mjs", BIN))
        check("update", lambda: crypto_trial("rust/api/tests/update.py"))
        for name in ["isolation", "scale"]:
            check(name, lambda: command(sys.executable, f"rust/api/tests/{name}.py", BIN))
        check("calendar-fixture-custody", lambda: command(
            "node", "--test", HERE / "http-fixtures.test.mjs", HERE / "calendar-fixtures.test.mjs",
            HERE / "first-run-reference.test.mjs"))
        check("session-schedule",lambda:command(sys.executable,"-Bu","rust/api/tests/session_schedule.py",BIN))
        results["http-continuity"] = continuity.run(ROOT, BIN)
        scheduled_checks(results)
        # Require executable receipts for every parity lane. A missing suite
        # cannot turn green by shrinking the reference snapshot.
        for issue, name in [(2248, "http"), (2250, "operations"),
                            (2252, "providers"), (2253, "clients")]:
            path = HERE / (name + ".mjs")
            if name == "clients" and path.is_file():
                results[name] = consumers.installed()
            elif not path.is_file():
                results[name] = {"ok": False, "missingSuite": issue}
            else:
                try:
                    results[name] = suite_receipts.execute(
                        name, path, BIN, ROOT,
                        continuity_ok=name == "http" and results["http-continuity"]["ok"] is True)
                except (OSError, subprocess.SubprocessError) as exc:
                    results[name] = {"ok": False, "error": type(exc).__name__}
        if live_continuity:
            check("provider-setup-coverage", lambda: provider_setup.reconcile(
                results, linux_all=live_continuity, participants=setup_participants(),
                reader=client_inputs.READER))
    reference = json.loads((HERE / "reference.json").read_text(encoding="utf8"))
    gaps = missing(reference, results)
    ok = all(item["ok"] for item in results.values())
    qualified = args.scope == "all" and ok and not any(gaps.values())
    print(json.dumps({"scope": args.scope, "checks": results, "outsideNativeProof": gaps,
                      "qualified": qualified, "ok": qualified if args.scope == "all" else ok}))
    return int(not (qualified if args.scope == "all" else ok))


if __name__ == "__main__":
    sys.exit(main())
