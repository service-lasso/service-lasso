"""Rehearse all five installed Rust components without a wrapper or publication."""
import gzip
import io
import json
from pathlib import Path
import platform
import subprocess
import sys
import shutil
import tarfile
import tempfile

from installed_rust import LIMIT, decode, digest, read, rehearse, require, unpack
import rust_channel

NAME = "service-lasso-tui"


def extract(pin):
    require(pin.keys() == {"path", "version", "revision", "sha256", "binarySha256"},
            "TUI fields")
    archive = {k: v for k, v in pin.items() if k != "binarySha256"}
    data = unpack(archive, {NAME})[NAME]
    require(digest(data) == pin["binarySha256"], "TUI payload")
    require(pin["version"] == "0.1.0-dev." + pin["revision"][:12], "TUI version")
    raw = read(Path(pin["path"]), LIMIT)
    require(digest(raw) == pin["sha256"], "changed TUI")
    # An archive iterator can hide extension records. Compare every raw byte,
    # including the very first header and all terminal padding, to closed USTAR.
    expected = io.BytesIO()
    with tarfile.open(fileobj=expected, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        header = tarfile.TarInfo(NAME)
        header.mode, header.size = 0o755, len(data)
        tar.addfile(header, io.BytesIO(data))
    with gzip.GzipFile(fileobj=io.BytesIO(raw)) as stream:
        require(stream.read(LIMIT + 1) == expected.getvalue(), "noncanonical USTAR")
    return data


def stage(pin, root):
    path = root / NAME
    data = extract(pin)
    with path.open("xb") as output:
        output.write(data)
    path.chmod(0o500)
    result = subprocess.run([path, "--version"], capture_output=True, timeout=10,
                            cwd=root, env={"PATH": "", "HOME": str(root)}, check=True)
    require(result.stdout == f"{pin['version']} {pin['revision']}\n".encode()
            and not result.stderr and read(path, LIMIT) == data, "TUI identity")
    return dict(path=str(path), sha256=pin["binarySha256"])


def run(pins):
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "host")
    require(pins.keys() == {"releases", "tui", "fixtures"}, "pin fields")
    tmp = tempfile.mkdtemp(prefix="installed-suite-")
    try:
        tui = stage(pins["tui"], Path(tmp))
        trial = dict(archives=pins["releases"]["current"], fixtures=pins["fixtures"], tui=tui)
        files = rust_channel.inputs(trial)
        fixture = Path(tmp) / "lasso-process-fixture"
        fixture.write_bytes(files[fixture.name])
        fixture.chmod(0o500)
        returning = rehearse(pins["releases"], fixture, Path(tui["path"]), tui["sha256"])
        signed = rust_channel.exercise(trial)
        require(returning["tuiDevelopment"] == signed["hashes"][rust_channel.TUI]
                == tui["sha256"] and len(returning["runs"]) == 3, "cross-trial identity")
        require(extract(pins["tui"]) == read(Path(tui["path"]), LIMIT), "changed TUI")
    except BaseException:
        print("Retained private staging:", tmp, file=sys.stderr)
        raise
    shutil.rmtree(tmp)
    return dict(qualified=False, scope="linux-x64-development-archives",
                tuiRevision=pins["tui"]["revision"], tuiArchive=pins["tui"]["sha256"],
                returning=returning, signed=signed)


if __name__ == "__main__":
    require(len(sys.argv) == 2, "trusted pin file required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536)))))
