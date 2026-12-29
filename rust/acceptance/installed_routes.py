"""Cold local archive install and verified offline reuse. No private inputs, network acquisition or public pins."""
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

from installed_rust import CLI, LIMIT, decode, digest, read, require, verify
from installed_suite import NAME, extract

CATALOG = Path(__file__).resolve().parents[2] / "services"


def provision(home, role, pin, files):
    manifest = decode(read(CATALOG / role / "service.json", 1048576))
    version = pin["version"]
    manifest["version"] = manifest["artifact"]["source"]["tag"] = version
    repo = manifest["artifact"]["source"]["repo"]
    platform = "linux-x64"
    entry = manifest["artifact"]["platforms"][platform]
    source = Path(pin["path"])
    blob = read(source, LIMIT)
    require(digest(blob) == pin["sha256"], "archive changed")
    url = f"https://github.com/{repo}/releases/download/{version}/{source.name}"
    entry.update(assetName=source.name, assetUrl=url, sha256=pin["sha256"])
    provider = home / "services" / role
    provider.mkdir(parents=True)
    (provider / "service.json").write_text(json.dumps(manifest))
    (home / "workspace" / ".service-lasso-operators").mkdir(mode=0o700, parents=True, exist_ok=True)
    (provider / "candidate.archive").write_bytes(blob)
    name = "cold::install_operator"
    result = subprocess.run(
        ["cargo", "test", "--locked", "--manifest-path", "rust/catalog/Cargo.toml",
         "--lib", name, "--", "--ignored", "--exact", "--format", "pretty", "--color", "never"],
        cwd=CATALOG.parent, timeout=900, check=True, text=True, stdout=subprocess.PIPE,
        env=dict(os.environ, LASSO_COLD_HOME=str(home), LASSO_COLD_OPERATOR=role))
    require(result.stdout.splitlines().count(f"test {name} ... ok") == 1, "cold install receipt")
    command = Path(read(provider / "installed-path", 8192).decode())
    cache = home / "workspace" / ".service-lasso-operators"
    require(command.parent.parent.parent == cache and command.parent.name == "payload"
            and command.name == entry["command"].removeprefix("./"), "installer path")
    require(read(command, LIMIT) == files[command.name], "installed client bytes")
    require(read(command.parent.parent / "source.archive", LIMIT) == blob, "source archive")
    return command


def exercise(pins):
    current = pins["releases"]["current"]
    files = verify(current)
    tui = extract(pins["tui"])
    root = Path(tempfile.mkdtemp(prefix="installed-routes-")).resolve()
    temp = str(root)
    try:
        launcher = root / "service-lasso"
        launcher.write_bytes(files[launcher.name])
        launcher.chmod(0o500)

        def call(client, word, success=True):
            result = subprocess.run([launcher, client, word], cwd=root, timeout=15,
                                    env={"PATH": "", "HOME": temp, "TERM": "xterm-256color"},
                                    stdin=subprocess.DEVNULL, capture_output=True)
            require(result.returncode == (0 if success else 1), f"{client} {word} status")
            if not success:
                require(not result.stdout, "unexpected client output")
            return result.stdout

        for client, pin, data in [("cli", current["cli"], {n: files[n] for n in CLI}),
                                  ("tui", pins["tui"], {NAME: tui})]:
            call(client, "--version", False)
            command = provision(root, "@" + client, pin, data)
            require(pin["version"].encode() in call(client, "--version"), "client version")
            require(b"service-lasso" in call(client, "--help").lower(), "client help")
            original = read(command, LIMIT)
            command.write_bytes(tui if client == "cli" else files["service-lassoctl"])
            call(client, "--help", False)
            command.write_bytes(original)
            archive = command.parent.parent / "source.archive"
            source = bytearray(read(archive, LIMIT))
            source[-1] ^= 1
            archive.write_bytes(source)
            call(client, "--version", False)
        require(read(launcher, LIMIT) == files[launcher.name], "launcher changed")
    except BaseException:
        print("Private operator evidence retained at", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return dict(qualified=False, scope="linux-x64-local-archive-routing", coldInstalls=2,
                versionChecks=2, helpChecks=2, refusals=6)


if __name__ == "__main__":
    require(len(sys.argv) == 2, "trusted pin file required")
    print(json.dumps(exercise(decode(read(Path(sys.argv[1]), 65536)))))
