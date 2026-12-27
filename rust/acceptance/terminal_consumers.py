"""Build immutable qualification-only terminal consumers outside both checkouts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

RUST = "25e8c1592b3027cb07af6fc1150bfebc6fc4d7f3"
GO = "c8009ca37ce4dd4e198c00b16d94e72eee4c6a1b"
API_TREE = "96591a739f81251272eaa02edd166d3527c0893a"
GO_FIXTURE = "e9a63b7662fcccddbfbd5ee5440e0dd80e448f61591269488bd148c3ed342c7f"


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def source(root, work, revision, paths):
    local = Path(os.environ.get("LASSO_ACCEPTANCE_TUI_SOURCE", Path(root).parent / "service-lasso-tui"))
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GIT_NO_REPLACE_OBJECTS="1")
    if not local.is_dir() or subprocess.run(["git", "cat-file", "-e", revision + "^{commit}"],
            cwd=local, env=env, timeout=30, stderr=subprocess.DEVNULL).returncode:
        local = work / "objects"
        subprocess.run(["git", "init", "--bare", "--quiet", local], check=True, timeout=30, env=env)
        subprocess.run(["git", "fetch", "--depth=1", "--no-tags",
            "https://github.com/service-lasso/service-lasso-tui.git", revision],
            cwd=local, check=True, timeout=180, env=env, stdout=sys.stderr)
    if revision == GO:
        tree = subprocess.check_output(["git", "rev-parse", revision + ":internal/api"], cwd=local, env=env, timeout=30).decode().strip()
        if tree != API_TREE:
            raise ValueError("reference API tree changed")
    archive = work / "source.tar"
    with archive.open("xb") as output:
        subprocess.run(["git", "archive", "--format=tar", revision, *paths], cwd=local,
            env=env, stdout=output, check=True, timeout=90)
    size = count = 0
    with tarfile.open(archive) as items:
        for member in items:
            components = Path(member.name).parts
            size += member.size
            count += 1
            if not (member.isfile() or member.isdir()) or not components or Path(member.name).is_absolute() or ".." in components or size > 128 * 1024 * 1024 or count > 10000:
                raise ValueError("unexpected acceptance source member")
            items.extract(member, work, filter="data")
    return digest(archive)


def build(root, directory):
    work = Path(directory)
    rust, go = work / "rust-consumer", work / "go-consumer"
    rust.mkdir(mode=0o700)
    go.mkdir(mode=0o700)
    rust_archive = source(root, rust, RUST, ["rust"])
    env = dict(os.environ, CARGO_TARGET_DIR=str(rust / "target"), CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0")
    env.pop("CARGO_BUILD_TARGET", None)
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", "rust/Cargo.toml", "-p", "lasso-core",
        "--example", "terminal_contract_probe"], cwd=rust, env=env, check=True, timeout=900, stdout=sys.stderr)
    rust_binary = rust / "target/debug/examples/terminal_contract_probe"
    go_archive = source(root, go, GO, ["go.mod", "go.sum", "internal/api", "internal/lifetime", "rust/tests/fixtures/terminal_native_probe.go"])
    fixture = go / "rust/tests/fixtures/terminal_native_probe.go"
    if digest(fixture) != GO_FIXTURE:
        raise ValueError("reference fixture changed")
    overlay = go / "overlay.json"
    overlay.write_text(json.dumps({"Replace": {str(go / "internal/api/zz_native375_terminal_test.go"): str(fixture)}}))
    go_binary = go / "probe.test"
    go_tool = os.environ.get("LASSO_ACCEPTANCE_GO", shutil.which("go"))
    if not go_tool:
        raise ValueError("reference Go compiler unavailable")
    env = dict(os.environ, GOCACHE=str(go / "cache"), GOMODCACHE=str(go / "modules"), GOTOOLCHAIN="auto", CGO_ENABLED="0")
    subprocess.run([go_tool, "test", "-mod=readonly", "-tags", "terminal375probe", "-overlay", str(overlay),
        "./internal/api", "-run", "^TestNativeTerminal375$", "-c", "-o", str(go_binary)],
        cwd=go, env=env, check=True, timeout=900, stdout=sys.stderr)
    for binary in [rust_binary, go_binary]:
        if not binary.is_file() or binary.is_symlink():
            raise ValueError("consumer binary unavailable")
    identities = {"rust": {"source": RUST, "archiveSha256": rust_archive, "sha256": digest(rust_binary)},
                  "go": {"source": GO, "apiTree": API_TREE, "archiveSha256": go_archive, "fixtureSha256": GO_FIXTURE, "sha256": digest(go_binary)}}
    return rust_binary, go_binary, identities


def execute(root, binary, directory, *, timed=False, catalog=False):
    root, binary, directory = Path(root).resolve(), Path(binary).resolve(), Path(directory).resolve()
    directory.mkdir(mode=0o700)
    try:
        rust, go, identities = build(root, directory)
        env = dict(os.environ, TERMINAL_RUST_CLIENT_PROBE=str(rust), TERMINAL_RUST_CLIENT_SHA256=identities["rust"]["sha256"],
                   TERMINAL_RUST_CLIENT_REVISION=RUST, TERMINAL_GO_CLIENT_PROBE=str(go),
                   TERMINAL_GO_CLIENT_SHA256=identities["go"]["sha256"], TERMINAL_GO_CLIENT_REVISION=GO,
                   TERMINAL_CATALOG_ECHO="1" if catalog else "0")
        node = os.environ.get("LASSO_ACCEPTANCE_NODE", "node")
        for script in ["terminal-http", *(["terminal-expiry"] if timed else [])]:
            with (directory / (script + ".log")).open("xb") as output:
                subprocess.run([node, root / "rust/acceptance" / (script + ".mjs"), binary], cwd=root,
                    env=env, stdout=output, check=True, timeout=1200)
        if digest(rust) != identities["rust"]["sha256"] or digest(go) != identities["go"]["sha256"]:
            raise ValueError("consumer changed during proof")
        result = {"qualified": False, "scope": "pinned-terminal-consumers", "consumers": identities,
                  "realExpiry": timed, "catalogRequested": catalog, "uiVerified": False}
        (directory / "receipt.json").write_text(json.dumps(result, indent=2) + "\n")
        return result
    except BaseException:
        print(json.dumps({"retainedTerminalConsumerFixture": str(directory)}), file=sys.stderr)
        raise


def run(check, root, binary, *, timed=False):
    if not sys.platform.startswith("linux"):
        return
    check("terminal-consumer-custody", lambda: subprocess.check_call([sys.executable, "-B", Path(root) / "rust/acceptance/test_terminal_consumers.py"], cwd=root, timeout=30))
    directory = Path(tempfile.mkdtemp(prefix="sl-terminal-consumers-"))
    directory.rmdir()
    check("terminal-http-pinned", lambda: execute(root, binary, directory, timed=timed))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", required=True)
    parser.add_argument("--binary-dir", required=True)
    parser.add_argument("--directory", required=True)
    parser.add_argument("--timed", action="store_true")
    parser.add_argument("--catalog", action="store_true")
    args = parser.parse_args()
    print(json.dumps(execute(args.root, args.binary_dir, args.directory, timed=args.timed, catalog=args.catalog)))
