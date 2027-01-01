"""Native Windows development package and cold-cache preflight, not journey qualification."""
import hashlib
import json
import os
import re
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
from contextlib import ExitStack

RECIPE = Path(__file__).resolve().parents[1]
recipe = runpy.run_path(str(RECIPE / "scripts/installed-hosts.py"))
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
import installed_windows_candidate as candidate
candidate.apply(recipe)
import installed_windows_inputs as inputs
import windows_reload_controller
import windows_signed_update
import windows_interrupted_update
import windows_supervised_recovery
import windows_tui_builder
import windows_package_diagnostics
import windows_core_builder
import windows_cold_install
import windows_partial_progress
from windows_journey_receipt import REMAINING


def run(sources, output, host):
    with ExitStack() as core_custody:
        return run_with_custody(sources, output, host, core_custody)


def run_with_custody(sources, output, host, core_custody):
    require = recipe["require"]
    require(host in ("win32-x64", "win32-arm64"), "host")
    source_revision = os.environ.get("TEST_SOURCE_SHA", "")
    run_id, attempt = os.environ.get("GITHUB_RUN_ID", ""), os.environ.get("GITHUB_RUN_ATTEMPT", "")
    require(re.fullmatch(r"[0-9a-f]{40}", source_revision) and re.fullmatch(r"[1-9][0-9]*", run_id)
            and re.fullmatch(r"[1-9][0-9]*", attempt), "test and run identities")
    def recipe_unchanged():
        require(recipe["run"](RECIPE, "git", "rev-parse", "HEAD") == source_revision
                and not recipe["run"](RECIPE, "git", "status", "--porcelain", "--untracked-files=all"),
                "test source identity")
    recipe_unchanged()
    native = json.loads(subprocess.check_output([sys.executable, "-B", RECIPE / "scripts/installed-windows-host.py", host], text=True))
    require(native["target"] == host, "host identity")
    expected = {**recipe["REVISIONS"], **recipe["PREVIOUS"], "tui-builder": candidate.BUILDER}
    def sources_unchanged():
        for name, revision in expected.items():
            path = sources / name
            require(recipe["run"](path, "git", "rev-parse", "HEAD") == revision
                    and not recipe["run"](path, "git", "status", "--porcelain", "--untracked-files=all"),
                    "source identity")
    sources_unchanged()
    output.mkdir(mode=0o700)
    causes = []
    def phase(label, operation):
        try:
            return operation()
        except BaseException as error:
            causes.append(windows_package_diagnostics.project(label, error))
            (output / "package-diagnostic.json").write_text(json.dumps(dict(causes=causes)), encoding="utf-8")
            raise
    def packages():
        core, core_handles = phase("build-core", lambda: windows_core_builder.build(recipe, sources, output, host, core_custody))
        cli = phase("build-cli", lambda: candidate.bind_cli_manifest(
            output, recipe["build"](sources, output, "cli", host), host))
        tui, materialization = phase("build-tui-producer", lambda: windows_tui_builder.build(
            sources / "tui-builder", sources / "tui", output / "tui", output / "tui-build", host))
        return dict(core=core, cli=cli, tui=tui), materialization, core_handles
    current, materialization, core_handles = packages()
    previous = phase("build-prior", lambda: {role: recipe["build"](sources, output, "before-" + role, host)
                                               for role in ("core", "cli")})
    pins_raw = json.dumps(dict(current=current, prior=previous), sort_keys=True).encode()
    (output / "pins.json").write_bytes(pins_raw)
    for pair in (current, previous):
        inputs.core(pair["core"], host)
        cli = {key: pair["cli"][key] for key in ("path", "sha256", "version", "revision")}
        cli_hash = inputs.client(cli, host, "cli")
        if "binarySha256" in pair["cli"]:
            require(cli_hash == pair["cli"]["binarySha256"], "CLI binary identity")
    tui = {key: current["tui"][key] for key in ("path", "sha256", "version", "revision", "binarySha256")}
    inputs.client(tui, host, "tui")
    home = Path(tempfile.mkdtemp(prefix="installed-routes-", dir=Path.home())).resolve()
    try:
        for role in ("cli", "tui"):
            command, archive = phase("cold-" + role,
                                     lambda: windows_cold_install.run(recipe, sources, home, host, role, current[role], output))
            require(hashlib.sha256(command.read_bytes()).hexdigest() == current[role]["binarySha256"]
                    and hashlib.sha256(archive.read_bytes()).hexdigest() == current[role]["sha256"], "cold identity")
        pins = dict(current=current, prior=previous)
        producer = {**candidate.PRODUCER, "materialization": materialization}
        def verify_sources():
            sources_unchanged(); recipe_unchanged()
            _, observed_materialization = windows_tui_builder.verify_builder(sources / "tui-builder")
            require(observed_materialization == materialization, "producer source drift")
            windows_tui_builder.verify_source(sources / "tui", candidate.TUI, candidate.TUI_TREE)
            require((output / "pins.json").read_bytes() == pins_raw, "pin set drift")
            for pair in (current, previous):
                for pin in pair.values():
                    require(recipe["pin"](Path(pin["path"]))["sha256"] == pin["sha256"], "archive drift")
            return windows_partial_progress.binding(pins, output, host, source_revision, run_id, attempt, expected, producer)
        keyboard = signed = interrupted = None
        signed_verified = interrupted_verified = False
        keyboard_error = None
        try:
            keyboard = phase("installed-journey", lambda: windows_reload_controller.execute(
                home, output, sources, current, host, inputs, producer, verify_sources))
        except BaseException as error:
            # Proceed only after the prior and failed replacement Jobs have both
            # positively exited; the retained workspace itself is never reused.
            partial = json.loads((output / "keyboard-progress.json").read_bytes())
            diag = json.loads((output / "launcher-diagnostic.json").read_bytes())
            require(windows_partial_progress.allow_independent_after_reopen(partial, diag, verify_sources()),
                    "independent continuation custody")
            keyboard_error = error
        try:
            signed = phase("signed-update", lambda: windows_signed_update.run(home, output, sources, current, host, inputs, core_handles))
            def verify_signed():
                try:
                    verify_sources()
                except OSError:
                    raise ValueError("signed source revalidation unavailable") from None
                try:
                    row = windows_partial_progress.independent(
                        "signed-update", signed, pins, output, host, source_revision, run_id, attempt, expected, producer)
                except OSError:
                    raise ValueError("signed fixture revalidation unavailable") from None
                try:
                    windows_partial_progress.write_independent(output / "signed-partial.json", row)
                except OSError:
                    raise ValueError("signed receipt write unavailable") from None
                return True
            signed_verified = phase("signed-update", verify_signed)
        except BaseException:
            # If the test did not return successfully, require its own positive
            # complete-Job cleanup before starting an independent case.
            if signed is None:
                diag_path = output / "signed-diagnostic.json"
                require(diag_path.is_file(), "independent signed custody")
                diag = json.loads(diag_path.read_bytes())
                require(windows_partial_progress.allow_after_signed_failure(diag), "independent signed custody")
        try:
            interrupted = phase("interrupted-update", lambda: windows_interrupted_update.run(home, output, sources, current, host, inputs))
            def verify_interrupted():
                verify_sources()
                row = windows_partial_progress.independent(
                    "interrupted-update", interrupted, pins, output, host, source_revision, run_id, attempt, expected, producer)
                windows_partial_progress.write_independent(output / "interrupted-partial.json", row)
                return True
            interrupted_verified = phase("interrupted-update", verify_interrupted)
        except BaseException:
            if keyboard_error is None:
                raise
        if interrupted is None:
            diag_path = output / "interrupted-diagnostic.json"
            require(diag_path.is_file() and windows_partial_progress.allow_after_interrupted_failure(
                json.loads(diag_path.read_bytes())), "independent interrupted custody")
        try:
            supervised = phase("supervised-gateway", lambda: windows_supervised_recovery.run(
                home, output, sources, current, host, inputs, verify_sources))
            def verify_supervised():
                partial = json.loads((output / "keyboard-progress.json").read_bytes())
                return windows_partial_progress.supervised(supervised, verify_sources(), partial)
            row = phase("supervised-validation", verify_supervised)
            phase("supervised-receipt", lambda: windows_partial_progress.write_independent(
                output / "supervised-partial.json", row))
        except BaseException:
            if keyboard_error is None:
                raise
        if keyboard_error is not None:
            raise keyboard_error
        require(signed_verified and interrupted_verified, "independent evidence incomplete")
        sources_unchanged()
        recipe_unchanged()
        require((output / "pins.json").read_bytes() == pins_raw, "pin set drift")
        for pin in [*current.values(), *previous.values()]:
            require(recipe["pin"](Path(pin["path"]))["sha256"] == pin["sha256"], "archive drift")
    except BaseException:
        print("Generated failure fixture remains ephemeral and is not exported.", file=sys.stderr)
        raise
    shutil.rmtree(home)
    for held in core_handles:
        held.verify()
    linker_receipt = (hashlib.sha256((output / 'core-linker-provenance.json').read_bytes()).hexdigest()
                      if host == 'win32-arm64' else None)
    return dict(qualified=False, scope="windows-development-package-preflight", host=native, sources=expected,
                coreLinkerReceiptSha256=linker_receipt,
                producer={**candidate.PRODUCER, "materialization": materialization},
                testSourceRevision=source_revision, runId=run_id, runAttempt=attempt,
                keyboardReload=keyboard, signedUpdate=signed, interruptedUpdate=interrupted,
                hashes={"current": {k: v["sha256"] for k, v in current.items()},
                        "prior": {k: v["sha256"] for k, v in previous.items()}}, coldInstalls=2,
                remaining=REMAINING.copy())


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("source root, fresh output and native host required")
    try:
        print(json.dumps(run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
    except BaseException:
        print("Native Windows development run failed; see closed diagnostics.", file=sys.stderr)
        raise SystemExit(1)
