"""Offline catalog reuse only. No private inputs, network acquisition or public pins."""
import json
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
    selection = dict(service_id=role, version=version, host=dict(platform="linux", arch="x64"),
                     platform_key=platform, repo=repo, tag=version, asset_name=source.name,
                     archive_type="tar.gz", asset_url=url, sha256=pin["sha256"],
                     checksum_asset=entry["checksum"]["assetName"], command=entry["command"], args=[])
    key = digest(json.dumps(selection, separators=(",", ":")).encode())
    active = home / "workspace" / ".service-lasso-operators" / key
    payload = active / "payload"
    payload.mkdir(parents=True)
    active.parent.chmod(0o700)
    command = payload / ("service-lassoctl" if role == "@cli" else NAME)
    for name, data in files.items():
        (payload / name).write_bytes(data)
    command.chmod(0o700)
    (active / "source.archive").write_bytes(blob)
    receipt = dict(selection=selection, sha256=pin["sha256"], size=len(blob),
                   root=str(payload), command=str(command), args=[], reused=False,
                   files={k: digest(v) for k, v in files.items()})
    (active / "receipt.json").write_text(json.dumps(receipt))
    return command


def exercise(pins):
    current = pins["releases"]["current"]
    files = verify(current)
    tui = extract(pins["tui"])
    with tempfile.TemporaryDirectory(prefix="installed-routes-") as temp:
        root = Path(temp)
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
            archive.write_bytes(b"changed")
            call(client, "--version", False)
        require(read(launcher, LIMIT) == files[launcher.name], "launcher changed")
    return dict(qualified=False, scope="linux-x64-offline-routing",
                versionChecks=2, helpChecks=2, refusals=6)


if __name__ == "__main__":
    require(len(sys.argv) == 2, "trusted pin file required")
    print(json.dumps(exercise(decode(read(Path(sys.argv[1]), 65536)))))
