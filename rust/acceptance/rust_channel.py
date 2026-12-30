"""Linux source candidate continuity. No catalog, promotion or deployment authority."""
import json
from pathlib import Path
import platform
import subprocess
import sys
import shutil
import tempfile

from suite_receipts import verify_channel_identities
from installed_rust import COMPONENTS, LIMIT, decode, digest, read, require, verify

FIXTURES = {"lasso-process-fixture", "examples/unstable", "examples/channel-candidate"}
TUI = "service-lasso-tui-rs"
CLI = "service-lassoctl"


def inputs(pins):
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "host")
    require(pins.keys() == {"archives", "fixtures", "tui"}, "input set")
    require(pins["fixtures"].keys() == FIXTURES, "fixture set")
    verified = verify(pins["archives"])
    files = {key: verified[key] for key in COMPONENTS | {CLI}}
    for name, pin in {**pins["fixtures"], TUI: pins["tui"]}.items():
        require(pin.keys() == {"path", "sha256"}, "input fields")
        data = read(Path(pin["path"]), LIMIT)
        require(digest(data) == pin["sha256"] and len(data) >= 64
                and data[:6] == b"\x7fELF\x02\x01"
                and int.from_bytes(data[16:18], "little") in (2, 3)
                and data[18:20] == b"\x3e\0", "native input")
        files[name] = data
    require(len(set(map(digest, files.values()))) == len(files), "duplicate candidate")
    return files


def exercise(pins):
    files = inputs(pins)
    hashes = {name: digest(data) for name, data in files.items()}
    folder = tempfile.mkdtemp(prefix="rust-channel-")
    try:
        root = Path(folder).resolve()
        (root / "examples").mkdir(mode=0o700)
        for name, data in files.items():
            with (root / name).open("xb") as stream:
                stream.write(data)
            (root / name).chmod(0o500)
        driver = Path(__file__).resolve().parents[1] / "api/tests/update.py"
        # Isolated mode omits the script directory: restore only the pinned
        # sibling test sources, using a fresh cache before importing them.
        bootstrap = ("import runpy,sys,tempfile\n"
                     "from pathlib import Path\n"
                     "with tempfile.TemporaryDirectory(prefix='channel-pycache-') as cache:\n"
                     " sys.pycache_prefix=cache\n"
                     " sys.argv=sys.argv[1:]\n"
                     " sys.path.insert(0,str(Path(sys.argv[0]).resolve().parent))\n"
                     " runpy.run_path(sys.argv[0],run_name='__main__')\n")
        result = subprocess.run([sys.executable, "-I", "-B", "-c", bootstrap,
                                 driver, root, root / CLI, root / TUI],
                                timeout=180, capture_output=True)
        require(result.returncode == 0 and 0 < len(result.stdout) <= 65536, "signed trial")
        channel = decode(result.stdout.splitlines()[-1])
        operators = {role: hashes[name] for role, name in
                     (("@cli", CLI), ("@tui", TUI))}
        verify_channel_identities(channel, {name: hashes[name] for name in COMPONENTS}, operators)
        for name, expected in hashes.items():
            require(digest(read(root / name, LIMIT)) == expected, "changed candidate")
    except BaseException:
        print("Retained private staging:", folder, file=sys.stderr)
        raise
    shutil.rmtree(folder)
    return dict(qualified=False, scope="linux-x64-rust-source-channel", hashes=hashes,
                revisions={role: row["revision"] for role, row in pins["archives"].items()},
                stages=channel["stages"], retainedPane=True, cliReads=6, closed=True)


if __name__ == "__main__":
    require(len(sys.argv) == 2, "expected trusted pin file")
    print(json.dumps(exercise(decode(read(Path(sys.argv[1]), 65536)))))
