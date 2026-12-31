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

RECIPE = Path(__file__).resolve().parents[1]
recipe = runpy.run_path(str(RECIPE / "scripts/installed-hosts.py"))
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
import installed_windows_candidate as candidate
candidate.apply(recipe)
import installed_windows_inputs as inputs
import windows_reload_controller
import windows_signed_update
import windows_interrupted_update
import windows_tui_builder
from windows_journey_receipt import REMAINING


def run(sources, output, host):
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
    def phase(label, operation):
        try:
            return operation()
        except BaseException as error:
            kinds = {"CalledProcessError", "TimeoutExpired", "ValueError", "OSError", "Empty"}
            reason = type(error).__name__ if type(error).__name__ in kinds else "other"
            diagnostic = dict(phase=label, reason=reason, fixtureDisposition="ephemeral-not-exported")
            if isinstance(error, subprocess.CalledProcessError):
                raw = error.stdout or b""
                if isinstance(raw, str):
                    raw = raw.encode("utf-8", "replace")
                diagnostic["capturedOutputSha256"] = hashlib.sha256(raw).hexdigest()
            (output / "package-diagnostic.json").write_text(json.dumps(diagnostic), encoding="utf-8")
            raise
    def packages():
        core = recipe["build"](sources, output, "core", host)
        cli = recipe["build"](sources, output, "cli", host)
        tui = windows_tui_builder.build(sources / "tui-builder", sources / "tui", output / "tui",
                                        output / "tui-build", host)
        return dict(core=core, cli=cli, tui=tui)
    current = phase("build-current", packages)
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
                                     lambda: recipe["install"](sources / "core", home, host, role, current[role]))
            require(hashlib.sha256(command.read_bytes()).hexdigest() == current[role]["binarySha256"]
                    and hashlib.sha256(archive.read_bytes()).hexdigest() == current[role]["sha256"], "cold identity")
        keyboard = phase("installed-journey", lambda: windows_reload_controller.execute(home, output, sources, current, host, inputs))
        signed = phase("signed-update", lambda: windows_signed_update.run(home, output, sources, current, host, inputs))
        interrupted = phase("interrupted-update", lambda: windows_interrupted_update.run(home, output, sources, current, host, inputs))
        sources_unchanged()
        recipe_unchanged()
        require((output / "pins.json").read_bytes() == pins_raw, "pin set drift")
        for pin in [*current.values(), *previous.values()]:
            require(recipe["pin"](Path(pin["path"]))["sha256"] == pin["sha256"], "archive drift")
    except BaseException:
        print("Generated failure fixture remains ephemeral and is not exported.", file=sys.stderr)
        raise
    shutil.rmtree(home)
    return dict(qualified=False, scope="windows-development-package-preflight", host=native, sources=expected,
                producer=candidate.PRODUCER.copy(),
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
