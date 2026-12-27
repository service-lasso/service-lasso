"""Native CI rehearsal from pinned, public development commits. Never publishes."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys

import tempfile
import shutil

REVISIONS = {
    "core": "637b68a8920767b0ec02bcdcd682e95478dafe8e",
    "cli": "d0837fbeb16937f30cf5c91d7b7fbc34755a592a",
    "tui": "1aa5bfdccd323f2003c516c9af933967848e2430",
}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def run(cwd, *cmd, timeout=1800):
    return subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, check=True,
                          text=True, timeout=timeout).stdout.strip()


def check_sources(root):
    for name, sha in REVISIONS.items():
        path = root / name
        require(path.resolve() == path and run(path, "git", "rev-parse", "HEAD") == sha
                and not run(path, "git", "status", "--porcelain", "--untracked-files=all"),
                f"wrong or dirty {name}")


def pin(path):
    require(path.resolve() == path and path.is_file(), "archive path")
    return dict(path=str(path), sha256=sha256(path.read_bytes()).hexdigest())


def build(sources, output, role, host):
    rev = REVISIONS[role]
    dest = output / role
    cli = role == "cli"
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


def packages(sources, output, host):
    core = build(sources, output, "core", host)
    cli = build(sources, output, "cli", host)
    terminal = host.replace("x64", "amd64")
    tui = json.loads(run(sources / "tui", sys.executable, "-B", "rust/packaging/native_archive.py",
                         output / "tui", output / "tui-build", terminal))
    require(tui["target"] == terminal and tui["revision"] == REVISIONS["tui"]
            and Path(tui["path"]).parent == output / "tui" and pin(Path(tui["path"]))["sha256"] == tui["sha256"],
            "TUI archive identity")
    manifest = json.loads((output / "cli/candidate.json").read_bytes())
    name = "service-lassoctl" + (".exe" if host.startswith("win32-") else "")
    executable, = [entry for entry in manifest["inventory"] if entry["path"] == name]
    require(manifest["source"]["commit"] == cli["revision"] and manifest["target"] == host
            and manifest["assets"][0]["sha256"] == cli["sha256"]
            and manifest["productionCatalogAdmission"] is False, "CLI provenance")
    cli["binarySha256"] = executable["sha256"]
    return {"core": core, "cli": cli, "tui": tui}


def install(core, root, host, client, candidate):
    role = "@" + client
    definition = json.loads((core / "services" / role / "service.json").read_bytes())
    artifact = definition["artifact"]
    version = candidate["version"]
    definition["version"] = artifact["source"]["tag"] = version
    platforms = artifact["platforms"]
    if host == "win32-arm64" and client == "tui" and host not in platforms:
        # Development-only projection using the Windows command and ZIP layout.
        platforms[host] = dict(platforms["win32-x64"])
    entry = platforms[host]
    path = Path(candidate["path"])
    archive = path.read_bytes()
    require(sha256(archive).hexdigest() == candidate["sha256"], "archive changed")
    repo = artifact["source"]["repo"]
    entry.update(assetName=path.name, sha256=candidate["sha256"],
                 assetUrl=f"https://github.com/{repo}/releases/download/{version}/{path.name}")
    directory = root / "services" / role
    directory.mkdir(parents=True)
    (directory / "service.json").write_bytes(json.dumps(definition).encode())
    (directory / "candidate.archive").write_bytes(archive)
    cache = root / "workspace/.service-lasso-operators"
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    test = "cold::install_operator"
    # Rust fs::canonicalize uses the verbatim Windows prefix.
    home = str(root) if os.name != "nt" else '\\\\?\\' + str(root)
    receipt = subprocess.run(["cargo", "test", "--locked", "--manifest-path", "rust/catalog/Cargo.toml",
                              "--lib", test, "--", "--ignored", "--exact", "--format", "pretty", "--color", "never"],
                             env=dict(os.environ, LASSO_COLD_HOME=home, LASSO_COLD_OPERATOR=role),
                             cwd=core, timeout=900, check=True, text=True, stdout=subprocess.PIPE)
    require(receipt.stdout.splitlines().count(f"test {test} ... ok") == 1, "cold install skipped")
    command = Path((directory / "installed-path").read_bytes().decode())
    expected = ("service-lassoctl" if client == "cli" else "service-lasso-tui") + (".exe" if os.name == "nt" else "")
    require(command.is_absolute() and command.name == expected and command.parent.name == "payload"
            and command.parent.parent.parent.samefile(cache) and not command.is_symlink()
            and not command.parent.is_symlink() and not command.parent.parent.is_symlink(), "operator location")
    require(sha256(command.read_bytes()).hexdigest() == candidate["binarySha256"], "installed payload")
    source = command.parent.parent / "source.archive"
    require(not source.is_symlink() and source.read_bytes() == archive, "installed archive")
    return command, source


def exercise(sources, output, host):
    require(not sys.flags.optimize, "optimized interpreter")
    check_sources(sources)
    core = sources / "core"
    sys.path.insert(0, str(core / "rust/launcher/packaging"))
    import build as product
    from qualify import verify
    require(product.observed() == host and host in product.TARGETS, "wrong native host")
    triple = product.TARGETS[host][0]
    require("host: " + triple in run(core, "rustc", "-vV").splitlines(), "foreign compiler")
    output.mkdir(mode=0o700)
    pins = packages(sources, output, host)
    pin = pins["core"]
    held = verify(output / "core", pin["version"], pin["revision"], host, pin["sha256"])
    root = Path(tempfile.mkdtemp(prefix="installed-routes-", dir=Path.home())).resolve()
    try:
        launcher = root / ("service-lasso.exe" if os.name == "nt" else "service-lasso")
        image = held[launcher.name][0]
        product.native(image, host)
        launcher.write_bytes(image)
        launcher.chmod(0o700)
        env = {"PATH": "", "HOME": str(root), "TERM": "xterm-256color"}
        if os.name == "nt":
            env.update(SystemRoot=os.environ["SystemRoot"], USERPROFILE=str(root),
                       TEMP=str(root), TMP=str(root))

        def invoke(client, word, success):
            result = subprocess.run([launcher, client, word], cwd=root, env=env, timeout=30,
                                    stdin=subprocess.DEVNULL, capture_output=True)
            require(result.returncode == (0 if success else 1), f"{client} {word} status")
            require(success or not result.stdout, "unexpected output on refusal")
            return result.stdout

        for client in ("cli", "tui"):
            candidate = pins[client]
            invoke(client, "--version", False)
            command, archive = install(core, root, host, client, candidate)
            original = command.read_bytes()
            product.native(original, host)
            require(candidate["version"].encode() in invoke(client, "--version", True), "version")
            require(b"service-lasso" in invoke(client, "--help", True).lower(), "help")
            command.write_bytes(original + b"changed")
            invoke(client, "--help", False)
            command.write_bytes(original)
            require(candidate["version"].encode() in invoke(client, "--version", True), "restored client")
            archive.write_bytes(b"changed")
            invoke(client, "--version", False)
        require(launcher.read_bytes() == image, "launcher changed")
        check_sources(sources)
        for item in pins.values():
            require(sha256(Path(item["path"]).read_bytes()).hexdigest() == item["sha256"], "archive drift")
    except BaseException:
        print("Retained generated evidence at", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return dict(qualified=False, target=host, sources=REVISIONS, scope="installed-operator-routing",
                hashes={name: item["sha256"] for name, item in pins.items()},
                installs=2, helpChecks=2, versionChecks=4, refusals=6)


if __name__ == "__main__":
    require(len(sys.argv) == 4, "sources, new output directory and native host required")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
