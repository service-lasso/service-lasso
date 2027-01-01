"""Unattended migration checks. Only the controller needs build tools."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import suite_receipts
import migration_evidence
import store_evidence
import store_binding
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


def exact_case(crate, suite, name):
    result = subprocess.run(
        ["cargo", "test", "--locked", "--manifest-path", f"rust/{crate}/Cargo.toml",
         "--test", suite, name, "--", "--exact", "--format", "pretty", "--color", "never"],
        cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)), check=True,
        timeout=900, text=True, stdout=subprocess.PIPE)
    if result.stdout.splitlines().count(f"test {name} ... ok") != 1:
        raise RuntimeError("required test receipt missing")
    return {"suite": suite, "test": name}


def build(crate, *targets):
    command("cargo", "build", "--locked", "--manifest-path", f"rust/{crate}/Cargo.toml",
            *targets, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)))


def restart_doctor():
    # Pin only after all candidate binaries and examples are prepared.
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


def crypto_trial(script, receipt_name=None):
    def run(python):
        if receipt_name:
            return store_evidence.execute(receipt_name, BIN, ROOT, python)
        command(python, "-B", script, BIN)

    if importlib.util.find_spec("cryptography"):
        return run(sys.executable)
    with tempfile.TemporaryDirectory(prefix="lasso-trial-") as directory:
        command(sys.executable, "-m", "venv", directory)
        python = Path(directory) / "bin/python"
        command(python, "-m", "pip", "install", "--only-binary=:all:", "cryptography==46.0.5")
        return run(python)


def fail_store_binding(results, exc):
    for name in ("migration", *store_binding.TRIALS, "store-binding"):
        results[name] = {"ok": False, "error": type(exc).__name__}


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", choices=["native", "contracts", "all"], default="all")
    parser.add_argument("--prepared", action="store_true", help="reuse installed npm dependencies")
    args = parser.parse_args()
    results = {}

    def check(name, fn):
        try:
            results[name] = {"ok": True, "evidence": fn()}
        except restart_inputs.NativeRestartFailure as exc:
            results[name] = {"ok": False, "error": "NativeRestartFailure", "stage": "native", "substage": "native-suite", "category": exc.category, "nativeFailure": exc.classification}
        except restart_inputs.RestartProofFailure as exc:
            results[name] = {"ok": False, "error": "RestartProofFailure", "stage": exc.stage,
                             "substage": exc.substage, "category": exc.category}
        except (OSError, ValueError, subprocess.SubprocessError, RuntimeError) as exc:
            # Never mirror arbitrary response bodies or command environments.
            results[name] = {"ok": False, "error": type(exc).__name__}

    check("native", native)
    if args.scope != "native":
        if not args.prepared:
            check("npm", lambda: command("npm", "ci"))
        check("reference-build", lambda: command("npm", "run", "build"))
        check("inventory", lambda: command("node", HERE / "inventory.cjs"))
        check("ingress-viewer", lambda: command("node", HERE / "ingress.mjs", BIN))
        if sys.platform.startswith("linux"):
            check("echo-listener-readiness", lambda: command(sys.executable, "-B", "rust/adoption/migration/test_echo_listener.py"))
            check("protected-setup-readiness", lambda: command("node", HERE / "setup.mjs", BIN))

        check("embedded", lambda: command("node", HERE / "embedded.mjs", BIN))
        check("mcp", mcp)
        check("update-http-fixture-build", lambda: build("api", "--example", "update-http-fixture"))
        check("update-http", lambda: command("node", HERE / "update-http.mjs", BIN))
        check("fleet-http-client", lambda: command("node", HERE / "fleet.mjs", BIN))
        if sys.platform == "linux":
            check("restart-doctor", restart_doctor)
        check("resume", lambda: command("node", HERE / "resume.mjs", BIN))

        check("broker", lambda: command("node", "rust/api/tests/management.mjs", BIN))
        if args.scope == "all" or sys.platform.startswith("linux"):
            check("broker-telemetry", broker_telemetry)
        check("lifecycle-audit-http", lambda: command("node", HERE / "audit-http.mjs", BIN))
        check("dependency-http", lambda: command("node", HERE / "dependency-http.mjs", BIN))
    if args.scope == "all":
        check("packed-embedding", lambda: command("node", HERE / "packed-embedding.mjs", BIN))
        check("core-build", lambda: build("core", "--bins"))
        check("provider-workspace-build", lambda: build("state", "--bins"))
        check("public-discovery", lambda: command("node", HERE / "discovery.mjs", BIN))
        check("browser", lambda: command("node", "rust/api/tests/browser/run.mjs", BIN))
        check("catalog-admin", lambda: command("node", HERE / "admin.mjs", BIN))
        check("command-terminal", lambda: command(sys.executable, "-B", "rust/api/tests/commands.py", BIN))
        check("mcp-stdio", lambda: command("node", "rust/api/tests/stdio.mjs", BIN))
        check("workflow-scheduling", lambda: command(
            "cargo", "test", "--locked", "--manifest-path", "rust/workflows/Cargo.toml",
            "--test", "automation", "--test", "calendar", "--test", "policies",
            "--test", "ledger_versions", env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET))))
        check("receipt-retention", lambda: exact_case(
            "core", "lifecycle", "retirement_rejects_ambiguous_effects_and_corrupt_committed_history"))
        check("owned-http-readiness", lambda: exact_case(
            "core", "lifecycle", "owned_slow_http_rolls_back_on_exit_and_trickle"))
        check("owned-http-whole-deadline", lambda: exact_case(
            "core", "lifecycle", "owned_http_response_cannot_exceed_whole_start_deadline"))
        check("retired-replay", lambda: exact_case(
            "api", "gateway", "native_gateway_ownership_authorization_and_replay"))
        check("migration-build", lambda: build("adoption/migration", "--bins"))
        check("store-acquisition", lambda: build("catalog", "--example", "migration_store"))
        try:
            if not importlib.util.find_spec("cryptography"):
                with tempfile.TemporaryDirectory(prefix="lasso-localcert-") as directory:
                    command(sys.executable, "-m", "venv", directory)
                    python = Path(directory) / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
                    command(python, "-m", "pip", "install", "--only-binary=:all:", "cryptography==46.0.5")
                    results.update(store_binding.execute(ROOT, BIN, python))
            else:
                results.update(store_binding.execute(ROOT, BIN))
        except (OSError, subprocess.SubprocessError) as exc:
            fail_store_binding(results, exc)

        check("portable-rollback", lambda: command("node", "rust/adoption/portable.mjs", BIN))
        check("update", lambda: crypto_trial("rust/api/tests/update.py"))
        for name in ["isolation", "scale"]:
            check(name, lambda: command(sys.executable, f"rust/api/tests/{name}.py", BIN))
        check("calendar-fixture-custody", lambda: command(
            "node", "--test", HERE / "http-fixtures.test.mjs", HERE / "calendar-fixtures.test.mjs"))
        # Require executable receipts for every parity lane. A missing suite
        # cannot turn green by shrinking the reference snapshot.
        for issue, name in [(2248, "http"), (2250, "operations"),
                            (2251, "scheduled-api"), (2279, "calendar-api"),
                            (2252, "providers"), (2253, "clients")]:
            path = HERE / (name + ".mjs")
            if not path.is_file():
                results[name] = {"ok": False, "missingSuite": issue}
            else:
                try:
                    results[name] = suite_receipts.execute(name, path, BIN, ROOT)
                except (OSError, subprocess.SubprocessError) as exc:
                    results[name] = {"ok": False, "error": type(exc).__name__}
    reference = json.loads((HERE / "reference.json").read_text(encoding="utf8"))
    gaps = missing(reference, results)
    ok = all(item["ok"] for item in results.values())
    qualified = args.scope == "all" and ok and not any(gaps.values())
    print(json.dumps({"scope": args.scope, "checks": results, "outsideNativeProof": gaps,
                      "qualified": qualified, "ok": qualified if args.scope == "all" else ok}))
    return int(not (qualified if args.scope == "all" else ok))


if __name__ == "__main__":
    sys.exit(main())
