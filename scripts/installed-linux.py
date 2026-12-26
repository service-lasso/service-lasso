"""Native CI rehearsal from pinned, public development commits. Never publishes."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys

REVISIONS = {
    "before-core": "01ad5702ecf96273758e5d79845d91741dcd6eed",
    "core": "95744f7de3c62e36d4c2d0f947132d98f56d9ea3",
    "before-cli": "a09e09fc1e06e44b528bc35132bfd5883b48e07c",
    "cli": "d0837fbeb16937f30cf5c91d7b7fbc34755a592a",
    "tui": "2aec15d904b60f4b63703085b1d94fd0ecc5a8f9",
    "trial": "7c7ae2206020c4383305109e1e1da74ea5b01198"
}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def run(cwd, *cmd, timeout=1800, umask=-1):
    return subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, check=True,
                          text=True, timeout=timeout, umask=umask).stdout.strip()


def check_sources(root):
    for name, sha in REVISIONS.items():
        path = root / name
        require(path.resolve() == path and run(path, "git", "rev-parse", "HEAD") == sha
                and not run(path, "git", "status", "--porcelain", "--untracked-files=all"),
                f"wrong or dirty {name}")


def target():
    kernel = os.uname()
    require(kernel.sysname == "Linux" and kernel.machine in ("x86_64", "aarch64"), "native Linux")
    return "linux-x64" if kernel.machine == "x86_64" else "linux-arm64"


def pin(path):
    require(path.resolve() == path and path.is_file(), "archive path")
    return dict(path=str(path), sha256=sha256(path.read_bytes()).hexdigest())


def build(sources, output, role, host):
    rev = REVISIONS[role]
    dest = output / role
    cli = role.endswith("cli")
    version = "0.1.0-dev." + rev[:7 if cli else 8]
    args = ["--output", dest, "--version", version, "--target-dir", output / ("cli-build" if cli else "core-build")]
    if cli:
        args += ["--target", host, "--source-sha", rev]
        script = "scripts/package-rust.py"
    else:
        args += ["--expected-target", host, "--source-revision", rev]
        script = "rust/launcher/packaging/build.py"
    row = json.loads(run(sources / role, sys.executable, "-B", script, *args))
    require(row["target"] == host and row["version"] == version, "builder target")
    if cli:
        require(row["source"]["commit"] == rev, "CLI revision")
        asset, = row["assets"]
        name = asset["name"]
    else:
        require(row["sourceRevision"] == rev, "Core revision")
        asset, name = row, row["archive"]
    require(Path(name).name == name, "archive name")
    result = pin(dest / name)
    require(result["sha256"] == asset["sha256"], "archive digest")
    return dict(result, version=version, revision=rev)


def exercise(sources, output, expected):
    host = target()
    require(host == expected and sys.flags.optimize == 0, "runner identity")
    check_sources(sources)
    output.mkdir(mode=0o700)
    releases = {}
    for label, prefix in [("prior", "before-"), ("current", "")]:
        releases[label] = {role: build(sources, output, prefix + role, host) for role in ("core", "cli")}
    terminal = host.replace("x64", "amd64")
    t = json.loads(run(sources / "tui", sys.executable, "-B", "rust/packaging/native_archive.py",
                       output / "tui", output / "tui-build", terminal))
    require(t["target"] == terminal and t["revision"] == REVISIONS["tui"]
            and Path(t["path"]).parent == output / "tui" and pin(Path(t["path"]))["sha256"] == t["sha256"],
            "TUI candidate")
    tui = {k: t[k] for k in ("path", "version", "sha256", "binarySha256", "revision")}
    trial = sources / "trial"
    os.environ["CARGO_TARGET_DIR"] = str(output / "drivers")
    for crate in ("process", "api"):
        run(sources / "core", "cargo", "build", "--locked", "--manifest-path",
            f"rust/{crate}/Cargo.toml", "--bins", "--examples")
    fixtures = {n: pin(output / "drivers/debug" / n) for n in
                ("lasso-process-fixture", "examples/unstable", "examples/channel-candidate")}
    pins = output / "pins.json"
    pins.write_text(json.dumps(dict(releases=releases, tui=tui, fixtures=fixtures)))
    check_sources(sources)
    run(trial, "npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", umask=0o022)
    receipt = output / "receipt.json"
    receipt.write_text(run(trial, sys.executable, "-B", "rust/acceptance/installed_controller.py",
                           pins, sources / "tui"))
    checks = run(trial, sys.executable, "-B", "rust/acceptance/installed_controller_refusals.py", pins, receipt)
    require(checks == "PASS: 26 altered installed receipts refused", "negative cases")
    report = json.loads(receipt.read_text())
    require(report["scope"] == host + "-installed-development" and report["qualified"] is False
            and report["pinSetSha256"] == pin(pins)["sha256"], "receipt binding")
    check_sources(sources)
    return dict(qualified=False, target=host, sources=REVISIONS, installed=report, controls=26)


if __name__ == "__main__":
    require(len(sys.argv) == 4, "sources, new output directory and native host required")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
