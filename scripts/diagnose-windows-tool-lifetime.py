"""Run a fresh generated native-tool lifetime experiment; never run its output."""
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

RECIPE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(RECIPE / "rust/acceptance"))


def run(host, receipt_path):
    from windows_tool_lifetime import run as observe
    from windows_tool_lifetime_receipt import write
    host_module = runpy.run_path(str(RECIPE / "scripts/installed-windows-host.py"))
    host_module["verify"](host)
    source = os.environ["TEST_SOURCE_SHA"]
    def git(*args):
        return subprocess.check_output(["git", "--no-replace-objects", "-C", str(RECIPE), *args], text=True).strip()
    if git("rev-parse", "HEAD") != source or git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("source identity")
    compiler = Path(subprocess.check_output(["rustup", "which", "rustc"], text=True, timeout=20).strip())
    if not compiler.is_absolute():
        raise ValueError("compiler identity")
    before = hashlib.sha256(compiler.read_bytes()).hexdigest()
    root = Path(tempfile.mkdtemp(prefix="tool-lifetime-", dir=os.environ["RUNNER_TEMP"])).resolve()
    row = observe(host, compiler, root, source, os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"])
    if row["rustcImage"] != before or hashlib.sha256(compiler.read_bytes()).hexdigest() != before:
        raise ValueError("compiler drift")
    if git("rev-parse", "HEAD") != source or git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("source drift")
    if row["fixtureDisposition"] == "removed":
        try:
            root.rmdir()
        except OSError:
            row["fixtureDisposition"] = "ephemeral-not-exported"
    write(receipt_path, row)
    if not row["naturalJobExit"] or row["rootExit"] != "zero" or row["failure"] != "none":
        raise ValueError("tool lifetime incomplete")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("native target and fresh receipt required")
    try:
        run(sys.argv[1], Path(sys.argv[2]))
    except BaseException:
        print("Generated native tool-lifetime observation unavailable.", file=sys.stderr)
        raise SystemExit(1)
