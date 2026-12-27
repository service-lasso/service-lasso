"""Build acceptance-only Rust consumers from immutable source, outside the checkout."""
import dashboard_inputs
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tarfile

TUI = "abb089f6c38deb44816923730e9293f7f165097a"
READER = "922167cde8f098f16a081ac373280da855e07ad8"
SOURCES = {
    TUI: ("service-lasso-tui", "rust/Cargo.toml", ["-p", "lasso-core", "--example", "contract_probe"],
          "examples/contract_probe"),
    READER: ("service-lasso", "rust/api/Cargo.toml", ["--bin", "lasso-gateway"], "lasso-gateway"),
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def extract(archive, directory):
    with tarfile.open(archive) as source:
        for member in source:
            parts = Path(member.name).parts
            if not (member.isfile() or member.isdir()) or parts[:1] != ("rust",) or ".." in parts:
                raise ValueError("unexpected pinned source entry")
            source.extract(member, directory, filter="data")


def build(root, directory, revision):
    repository, manifest, flags, name = SOURCES[revision]
    work = Path(directory).resolve() / repository
    work.mkdir(mode=0o700)
    local = Path(root) if revision == READER else Path(os.environ.get(
        "LASSO_ACCEPTANCE_TUI_SOURCE", Path(root).parent / repository))
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GIT_NO_REPLACE_OBJECTS="1", CARGO_TARGET_DIR=str(work / "target"))
    if not local.is_dir() or subprocess.run(
            ["git", "cat-file", "-e", revision + "^{commit}"], cwd=local,
            stderr=subprocess.DEVNULL, timeout=30, env=env).returncode:
        local = work / "objects"
        subprocess.run(["git", "init", "--bare", local], check=True, timeout=30,
                       stdout=sys.stderr, env=env)
        subprocess.run(["git", "fetch", "--depth=1", "--no-tags",
                        f"https://github.com/service-lasso/{repository}.git", revision],
                       cwd=local, env=env, check=True, timeout=180, stdout=sys.stderr)
    archive = work / "source.tar"
    with archive.open("xb") as output:
        subprocess.run(["git", "archive", "--format=tar", revision, "rust"],
                       cwd=local, env=env, stdout=output, check=True, timeout=90)
    extract(archive, work)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", manifest, *flags],
                   cwd=work, env=env, check=True, timeout=900, stdout=sys.stderr)
    binary = work / "target" / "debug" / (name + (".exe" if os.name == "nt" else ""))
    if not binary.is_file() or binary.is_symlink():
        raise ValueError("missing pinned binary")
    return binary, {"revision": revision, "sha256": digest(binary)}

def run_consumers(check, root, binary, *, dashboard=False):
    """Keep source probes separate from installed-client proof and host gates."""
    import tempfile
    import shutil

    here = Path(root) / "rust/acceptance"
    work = tempfile.mkdtemp(prefix="native-consumers-")
    completed = set()
    clean = False
    try:
        for revision, suites in [
            (TUI, ("fleet", "doctor-http", "operator-network", "operator-catalog",
                   "operator-registration", "operator-updates", "operator-broker") + (dashboard_inputs.SUITES if dashboard else ())),
            (READER, ("selected-actions",)),
        ]:
            try:
                probe, identity = build(root, work, revision)
            except (OSError, subprocess.SubprocessError, ValueError, tarfile.TarError) as exc:
                reason = type(exc).__name__
                def unavailable():
                    raise RuntimeError(reason)
                for suite in suites:
                    check("fleet-http-client" if suite == "fleet" else suite + "-pinned", unavailable)
                continue

            def exercise(suite):
                if suite in dashboard_inputs.SUITES:
                    if digest(probe) != identity["sha256"]:
                        raise ValueError("consumer changed before proof")
                    evidence = dashboard_inputs.exercise(suite, root, binary, work, revision)
                    completed.add(suite)
                    return evidence
                env = dict(os.environ)
                args = ["node", here / (suite + ".mjs"), binary]
                if revision == TUI:
                    for prefix in ("FLEET", "DOCTOR", "EXPLORER"):
                        env[prefix + "_RUST_CLIENT_PROBE"] = str(probe)
                        env[prefix + "_RUST_CLIENT_SHA256"] = identity["sha256"]
                    if suite.startswith("operator-") and suite != "operator-network":
                        args.extend([probe, identity["sha256"]])
                else:
                    args.append(probe)
                if digest(probe) != identity["sha256"]:
                    raise ValueError("consumer changed before proof")
                subprocess.run(args, env=env, cwd=root, check=True, timeout=900, stdout=sys.stderr)
                if digest(probe) != identity["sha256"]:
                    raise ValueError("consumer changed during proof")
                return dict(identity)

            for suite in suites:
                check("fleet-http-client" if suite == "fleet" else suite + "-pinned", lambda name=suite: exercise(name))
        clean = completed == set(dashboard_inputs.SUITES)
    finally:
        if clean or not dashboard:
            shutil.rmtree(work)
        else:
            print("Retained generated dashboard build at", work, file=sys.stderr)
