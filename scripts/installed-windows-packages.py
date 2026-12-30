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
import installed_windows_inputs as inputs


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
    expected = {**recipe["REVISIONS"], **recipe["PREVIOUS"]}
    def sources_unchanged():
        for name, revision in expected.items():
            path = sources / name
            require(recipe["run"](path, "git", "rev-parse", "HEAD") == revision
                    and not recipe["run"](path, "git", "status", "--porcelain", "--untracked-files=all"),
                    "source identity")
    sources_unchanged()
    output.mkdir(mode=0o700)
    current = recipe["packages"](sources, output, host)
    previous = {role: recipe["build"](sources, output, "before-" + role, host) for role in ("core", "cli")}
    for pair in (current, previous):
        inputs.core(pair["core"], host)
        cli = {key: pair["cli"][key] for key in ("path", "sha256", "version", "revision")}
        cli_hash = inputs.client(cli, host, "cli")
        if "binarySha256" in pair["cli"]:
            require(cli_hash == pair["cli"]["binarySha256"], "CLI binary identity")
    tui = {key: current["tui"][key] for key in ("path", "sha256", "version", "revision", "binarySha256")}
    inputs.client(tui, host, "tui")
    home = Path(tempfile.mkdtemp(prefix="installed-windows-preflight-", dir=Path.home())).resolve()
    try:
        for role in ("cli", "tui"):
            command, archive = recipe["install"](sources / "core", home, host, role, current[role])
            require(hashlib.sha256(command.read_bytes()).hexdigest() == current[role]["binarySha256"]
                    and hashlib.sha256(archive.read_bytes()).hexdigest() == current[role]["sha256"], "cold identity")
        sources_unchanged()
        recipe_unchanged()
        for pin in [*current.values(), *previous.values()]:
            require(recipe["pin"](Path(pin["path"]))["sha256"] == pin["sha256"], "archive drift")
    except BaseException:
        print("Retained generated preflight root:", home, file=sys.stderr)
        raise
    shutil.rmtree(home)
    return dict(qualified=False, scope="windows-development-package-preflight", host=native, sources=expected,
                testSourceRevision=source_revision, runId=run_id, runAttempt=attempt,
                hashes={"current": {k: v["sha256"] for k, v in current.items()},
                        "prior": {k: v["sha256"] for k, v in previous.items()}}, coldInstalls=2,
                remaining=["installed-cli-rest-mcp-tui", "replacement-continuity-reconnect", "interrupted-upgrade-rollback"])


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("source root, fresh output and native host required")
    print(json.dumps(run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
