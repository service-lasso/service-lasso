"""Native CI rehearsal from pinned, public development commits. Never publishes."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys

import tempfile
import shutil

PREVIOUS = {
    "before-core": "01ad5702ecf96273758e5d79845d91741dcd6eed",
    "before-cli": "a09e09fc1e06e44b528bc35132bfd5883b48e07c",
}

REVISIONS = {
    "core": "e5b692cd59678a7b8df83ddbbfc018942aa12f1f",
    "cli": "d0837fbeb16937f30cf5c91d7b7fbc34755a592a",
    "tui": "089ac0d404996d6eaed11bb9e2ef6a5a9b661e72",
}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def run(cwd, *cmd, timeout=1800, **kwargs):
    return subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, check=True,
                          text=True, timeout=timeout, **kwargs).stdout.strip()


def check_sources(root):
    revisions = {**REVISIONS, **PREVIOUS} if sys.platform == "linux" else REVISIONS
    for name, sha in revisions.items():
        path = root / name
        require(path.resolve() == path and run(path, "git", "rev-parse", "HEAD") == sha
                and not run(path, "git", "status", "--porcelain", "--untracked-files=all"),
                f"wrong or dirty {name}")


def pin(path):
    require(path.resolve() == path and path.is_file(), "archive path")
    return dict(path=str(path), sha256=sha256(path.read_bytes()).hexdigest())


def cargo_env(target):
    # Cargo can place intermediates outside --target-dir via build.build-dir.
    return dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target))


def build(sources, output, role, host):
    rev = (PREVIOUS if role.startswith("before-") else REVISIONS)[role]
    dest = output / role
    cli = role.endswith("cli")
    version = "0.1.0-dev." + rev[:7 if cli else 8]
    target = output / (role + "-build")
    args = ["--output", dest, "--version", version, "--target-dir", target]
    if cli:
        args += ["--target", host, "--source-sha", rev]
        script = "scripts/package-rust.py"
    else:
        args += ["--expected-target", host, "--source-revision", rev]
        script = "rust/launcher/packaging/build.py"
    row = json.loads(run(sources / role, sys.executable, "-B", script, *args, env=cargo_env(target)))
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
                         output / "tui", output / "tui-build", terminal,
                         env=cargo_env(output / "tui-build")))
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


def install(core, root, host, client, candidate, output):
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
    receipt = subprocess.run(["cargo", "test", "--locked", "--target-dir", output / "catalog-build",
                              "--manifest-path", "rust/catalog/Cargo.toml",
                              "--lib", test, "--", "--ignored", "--exact", "--format", "pretty", "--color", "never"],
                             env=dict(cargo_env(output / "catalog-build"), LASSO_COLD_HOME=home, LASSO_COLD_OPERATOR=role),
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


def sdk_inputs(output, pair):
    helpers = ("lasso-process-fixture", "examples/log-emitter", "examples/update-http-fixture")
    return dict(pair=pair, helpers={n: pin(output / "drivers/debug" / n) for n in helpers})


def transport_journeys(core, output, host, pair):
    pins = output / "sdk-pins.json"
    expected = json.dumps(sdk_inputs(output, pair)).encode()
    pins.write_bytes(expected)
    receipt = output / "transports.json"
    receipt.write_text(run(core, sys.executable, "-B", "rust/acceptance/installed_transports.py", pins))
    checks = run(core, sys.executable, "-B", "rust/acceptance/installed_transport_refusals.py", pins, receipt)
    require(checks.splitlines() == ["PASS: 34 altered installed SDK receipts refused",
                                    "PASS: 65 altered transport receipts refused"], "transport controls")
    require(pins.read_bytes() == expected and receipt.stat().st_size <= 65536, "transport inputs")
    report = json.loads(receipt.read_bytes())
    require(report["scope"] == host + "-installed-transports" and report["qualified"] is False,
            "transport host")
    return report


def linux_journeys(sources, output, host, packages):
    # Check prerequisite tools before any installed process or private fixture.
    core = sources / "core"
    run(core, "tmux", "-V")
    run(core, sys.executable, "-B", "-c", "import cryptography")
    run(core, "npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", umask=0o022)
    run(core, "npm", "run", "build", umask=0o022)
    run(core / "rust/api/tests", "node", "--input-type=module", "-e",
        "import '@modelcontextprotocol/sdk/client/index.js';"
        "import '@modelcontextprotocol/sdk/client/streamableHttp.js';")
    current = {role: {k: packages[role][k] for k in ("path", "sha256", "version", "revision")}
               for role in ("core", "cli")}
    prior = {role: build(sources, output, "before-" + role, host) for role in current}
    tui = {k: packages["tui"][k] for k in ("path", "version", "sha256", "binarySha256", "revision")}
    # The build and reference tools remain outside every installed process.
    os.environ["CARGO_TARGET_DIR"] = str(output / "drivers")
    os.environ["CARGO_BUILD_BUILD_DIR"] = str(output / "drivers")
    for crate in ("process", "api"):
        run(core, "cargo", "build", "--locked", "--manifest-path",
            f"rust/{crate}/Cargo.toml", "--bins", "--examples")
    fixtures = {n: pin(output / "drivers/debug" / n) for n in
                ("lasso-process-fixture", "examples/unstable", "examples/channel-candidate")}
    inputs = dict(releases=dict(prior=prior, current=current), tui=tui, fixtures=fixtures)
    pins = output / "pins.json"
    expected = json.dumps(inputs).encode()
    pins.write_bytes(expected)
    check_sources(sources)
    receipt = output / "installed.json"
    receipt.write_text(run(core, sys.executable, "-B", "rust/acceptance/installed_controller.py",
                           pins, sources / "tui"))
    checks = run(core, sys.executable, "-B", "rust/acceptance/installed_controller_refusals.py", pins, receipt)
    require(checks == "PASS: 37 altered installed receipts refused", "negative cases")
    require(pins.read_bytes() == expected and receipt.stat().st_size <= 65536, "receipt limit or pin drift")
    report = json.loads(receipt.read_bytes())
    require(report["scope"] == host + "-installed-development" and report["qualified"] is False
            and report["pinSetSha256"] == sha256(expected).hexdigest(), "receipt binding")
    verify_pair(packages, report)
    transports = transport_journeys(core, output, host, current)
    for item in [*prior.values(), *packages.values(), *fixtures.values()]:
        require(pin(Path(item["path"]))["sha256"] == item["sha256"], "post-trial artifact drift")
    check_sources(sources)
    return dict(controls=37, previous=PREVIOUS, installed=report, transports=transports, transportControls=99)


def verify_pair(packages, report):
    rows = report["receipts"]
    require(set(rows) == {"routes", "refusals", "direct", "catalog", "reload", "cancellation"},
            "incomplete client sessions")
    catalog = rows["catalog"]["runs"]
    require(len(catalog) == 3 and catalog[0] == catalog[2], "prior return")
    for role in ("core", "cli"):
        current = {k: packages[role][k] for k in ("sha256", "version", "revision")}
        require(catalog[1][role] == current, "current archive mismatch")
    require(catalog[1]["catalogLaunch"] == {k: packages[k]["sha256"] for k in ("cli", "tui")}
            and rows["direct"]["tuiArchive"] == packages["tui"]["sha256"], "operator binding")
    require([s for s, _ in rows["direct"]["signed"]["stages"]] ==
            ["baseline", "trial-refused", "activated", "recovered", "recovered-again", "rolled-back"],
            "signed stage order")
    require(len(rows["cancellation"]["runs"]) == 8 and rows["cancellation"]["interruptedDriverExits"] == 7,
            "incomplete cancellation")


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
            command, archive = install(core, root, host, client, candidate, output)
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
    report = dict(qualified=False, target=host, sources=REVISIONS, scope="installed-operator-routing",
                hashes={name: item["sha256"] for name, item in pins.items()},
                installs=2, helpChecks=2, versionChecks=4, refusals=6)
    if host in ("linux-x64", "linux-arm64"):
        report["linuxJourneys"] = linux_journeys(sources, output, host, pins)
    return report


if __name__ == "__main__":
    require(len(sys.argv) == 4, "sources, new output directory and native host required")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
