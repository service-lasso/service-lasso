"""Native, non-product ConPTY keyboard probe; outputs closed categories only."""
import hashlib
import json
import os
from pathlib import Path
import re
import select
import socket
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(REPO / "rust/acceptance"))
from windows_owned_job import OwnedJob
from windows_process_handles import Held
import installed_windows_inputs as inputs


def require(value, reason):
    if not value:
        raise ValueError(reason)


def child_run(executable, host):
    from winpty.enums import Backend
    from winpty.ptyprocess import PtyProcess
    binary = executable.read_bytes()
    inputs.native(binary, host)
    digest = hashlib.sha256(binary).hexdigest()
    root = Path(os.environ["RUNNER_TEMP"])
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(root), USERPROFILE=str(root), TEMP=str(root), TMP=str(root), TERM="xterm-256color")
    terminal = PtyProcess.spawn([str(executable)], cwd=str(root), env=env, dimensions=(24, 80), backend=Backend.ConPTY)
    held = None
    try:
        held = Held(terminal.pid, executable, digest)
        terminal.fileobj.settimeout(.1)
        data = bytearray()
        def receive(seconds):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                readable, _, _ = select.select([terminal.fileobj], [], [], min(.03, max(0, deadline-time.monotonic())))
                if readable:
                    try:
                        block = terminal.fileobj.recv(4096)
                    except (socket.timeout, BlockingIOError):
                        continue
                    if not block:
                        break
                    data.extend(block)
                    require(len(data) <= 65536, "capture bounds")
        deadline = time.monotonic() + 10
        while b"PROBE_READY" not in data and time.monotonic() < deadline:
            receive(.1)
            require(not held.exited(0), "early exit")
        require(b"PROBE_READY" in data, "readiness")
        for key in ("\x1b[19~", "\x1b[19~", "R", "r", "\x1b"):
            terminal.write(key)
            receive(.25)
        deadline = time.monotonic() + 20
        while terminal.isalive() and time.monotonic() < deadline:
            receive(.1)
        require(not terminal.isalive(), "exit timeout")
        code = terminal.wait()
        receive(.2)
        require(code == 0 and terminal.exitstatus == 0 and held.exited(1000), "exit status")
        matches = re.findall(rb"PROBE_EVENTS:([a-z0-9,:-]*)", data)
        require(len(matches) == 1, "event frame")
        events = matches[0].decode("ascii").split(",") if matches[0] else []
        codes = {"f8", "upper-r", "lower-r", "escape", "other"}
        kinds = {"press", "repeat", "release"}
        mods = {"shift", "plain"}
        require(len(events) <= 32 and all(len(parts := event.split(":")) == 3 and parts[0] in codes
                and parts[1] in kinds and parts[2] in mods for event in events), "event schema")
        terminal.close(force=False)
        if terminal._thread.is_alive():
            terminal.pty.cancel_io()
        terminal.fileobj.close(); terminal._server.close(); terminal._thread.join(timeout=2)
        require(not terminal._thread.is_alive(), "reader exit")
        return dict(qualified=False, scope=host + "-conpty-input-diagnostic", events=events,
                    imageSha256=digest, heldImage=True, ownerExited=True, fixtureDisposition="ephemeral-not-exported")
    finally:
        if held:
            held.close()


def main():
    require(len(sys.argv) in (3, 4) and sys.argv[2] in {"win32-x64", "win32-arm64"}, "arguments")
    exe, host = Path(sys.argv[1]).resolve(strict=True), sys.argv[2]
    source = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True, timeout=10).strip()
    require(source == os.environ["TEST_SOURCE_SHA"], "test source")
    if len(sys.argv) == 4:
        require(sys.argv[3] == "--child", "child argument")
        print(json.dumps(child_run(exe, host)))
        return
    child_env = {k: os.environ[k] for k in ("SystemRoot", "SYSTEMROOT", "WINDIR", "ComSpec", "PATHEXT",
                                              "PATH", "RUNNER_TEMP", "TEST_SOURCE_SHA") if k in os.environ}
    job = OwnedJob([sys.executable, "-I", "-B", str(Path(__file__).resolve()), str(exe), host, "--child"],
                   cwd=Path(os.environ["RUNNER_TEMP"]), env=child_env, stdin=subprocess.DEVNULL,
                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        out, err = job.process.communicate(timeout=50)
        require(job.process.returncode == 0 and not err and len(out) < 8192, "probe child")
        row = json.loads(out)
        job.wait_empty([], 10); job.close(); job = None
        row["jobEmpty"] = True
        row["testSource"] = source
        row["tuiSource"] = "089ac0d404996d6eaed11bb9e2ef6a5a9b661e72"
        row["crosstermVersion"] = "0.28.1"
        row["lockSha256"] = hashlib.sha256((REPO / "rust/acceptance/fixtures/conpty-input/Cargo.lock").read_bytes()).hexdigest()
        print(json.dumps(row, separators=(",", ":")))
    finally:
        if job is not None:
            job.abort([])


if __name__ == "__main__":
    try:
        main()
    except BaseException as exc:
        allowed = {"arguments", "child argument", "capture bounds", "early exit", "readiness", "exit timeout",
                   "exit status", "event frame", "event schema", "reader exit", "probe child", "test source"}
        reason = str(exc) if isinstance(exc, ValueError) and str(exc) in allowed else type(exc).__name__
        if reason not in allowed and reason not in {"OSError", "TimeoutExpired"}:
            reason = "other"
        print(json.dumps(dict(qualified=False, scope="conpty-input-diagnostic-failure", reason=reason)), file=sys.stderr)
        raise SystemExit(1)
