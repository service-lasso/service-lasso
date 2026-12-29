"""Rehearse a stopped Echo TUI store in private generated directories only."""
from contextlib import closing, contextmanager
from hashlib import sha256
import json
import os
from pathlib import Path
import pty
import select
import shutil
import signal
import sqlite3
import socket
from http.client import HTTPConnection
import subprocess
import sys
import tempfile
import termios
import time

if not __debug__ or sys.platform != "linux" or len(sys.argv) != 2:
    raise SystemExit("Linux with assertions and a build directory required")
os.umask(0o077)
bins = Path(sys.argv[1]).resolve(strict=True)
root = Path(tempfile.mkdtemp(prefix="lasso-migration-"))
native, catalog = root / "native", root / "catalog"
legacy, backup, returned = (root / k / "echo-tui" for k in ("legacy", "backup", "return"))
pin = "1ef3c0e61e7450d3eadfbbb62e87ecd50693b964b82e304fae014ce93425b078"


def rows(db):
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
        assert conn.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        return conn.execute("SELECT id,kind,detail,created_at FROM events ORDER BY id").fetchall()


def migrate(command, refusal=None):
    result = subprocess.run([bins / "lasso-migration-rehearsal", root, command],
                            capture_output=True, env={"PATH": ""}, timeout=12)
    if refusal:
        assert result.returncode == 1 and refusal in result.stderr.decode(), "unexpected refusal"
        return
    assert result.returncode == 0, "migration failed"
    return json.loads(result.stdout)


@contextmanager
def supervisor():
    with subprocess.Popen([bins / "lasso-native", "supervise", native, catalog,
                           bins / "lasso-process-custodian"], env={"PATH": ""}, cwd=native,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0) as owner:
        def receive():
            assert select.select([owner.stdout], [], [], 90)[0]
            return json.loads(owner.stdout.readline(262145))

        try:
            generation = receive()["generation"]

            def call(action):
                nonlocal generation
                owner.stdin.write(json.dumps(dict(action=action, generation=generation,
                                                  serviceId="echo-tui")).encode() + b"\n")
                reply = receive()
                assert reply["ok"] is True, action
                generation = reply["generation"]
                return reply["result"]
            yield call
        finally:
            owner.stdin.close()
            try:
                assert owner.wait(timeout=15) == 0
            except subprocess.TimeoutExpired:
                owner.kill()
                owner.wait(timeout=5)
                raise


def previous(folder, binary, manifest, expected=()):
    env = {k: v.replace("${SERVICE_ROOT}/runtime", ".") for k, v in manifest["env"].items()}
    env.update(TERM="xterm-256color", HOME=str(folder), PATH="")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        env["ECHO_PORT"] = str(port)
    pid, master = pty.fork()
    if pid == 0:
        try:
            os.chdir(folder)
            os.execve(binary, [str(binary), "-tui"], env)
        finally:
            os._exit(127)
    reaped = False
    try:
        termios.tcsetwinsize(master, (30, 100))
        screen = bytearray()
        deadline = time.monotonic() + 12
        while b"echo" not in screen.lower() or b"\x1b[" not in screen:
            assert time.monotonic() < deadline and len(screen) < 262144
            if select.select([master], [], [], .2)[0]:
                screen.extend(os.read(master, 8192))
        state = folder / "state.json"
        while not state.exists():
            assert time.monotonic() < deadline
            time.sleep(.025)
        while True:
            try:
                assert json.loads(state.read_bytes())["pid"] == pid
                break
            except (FileNotFoundError, json.JSONDecodeError):
                assert time.monotonic() < deadline
                time.sleep(.025)
        client = HTTPConnection("127.0.0.1", port, timeout=3)
        try:
            client.request("GET", "/sqlite")
            response = client.getresponse()
            assert response.status == 200
            events = json.loads(response.read(262145))["events"]
            seen = {e["id"]: (e["kind"], e["detail"], e["createdAt"]) for e in events}
            assert seen and all(seen.get(row[0]) == row[1:] for row in expected)
        finally:
            client.close()
        os.write(master, b"q")
        while time.monotonic() < deadline:
            who, status = os.waitpid(pid, os.WNOHANG)
            if who:
                reaped = True
                assert os.waitstatus_to_exitcode(status) == 0
                return
            time.sleep(.025)
        raise TimeoutError("Echo terminal did not exit")
    finally:
        os.close(master)
        if not reaped:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)


try:
    for folder in (native, catalog / "echo-tui", legacy, backup, returned):
        folder.mkdir(parents=True)
    (root / "REHEARSAL").write_bytes(b"generated-only-v1\n")
    manifest = json.loads((Path(__file__).resolve().parents[3] / "services/echo-tui/service.json").read_bytes())
    assert manifest["artifact"]["source"]["tag"] == "2026.10.28-75d046b"
    manifest["artifact"]["platforms"]["linux"]["sha256"] = pin
    (catalog / "echo-tui/service.json").write_text(json.dumps(manifest))
    with supervisor() as call:
        assert call("install")["sha256"] == pin
        assert call("configure")["configured"]
    base = native / ".service-lasso/native-state/services"
    program, = base.glob("artifacts/*/payload/echo-service")
    configured, = (p for p in base.glob("run/echo-tui/*") if p.is_dir())
    runtime = configured / "runtime"
    runtime.mkdir(mode=0o700, exist_ok=True)
    previous(legacy, program, manifest)
    source = legacy / "echo.sqlite"
    original = source.read_bytes()
    history = rows(source)
    assert history
    retired = (legacy / "state.json").read_bytes()
    migrate("echo-import", "no configured Echo")
    # Interrupt after the durable backup staging write, then recover it unchanged.
    with subprocess.Popen([bins / "lasso-migration-rehearsal", root, "echo-tui-import", "RestoreStaged"],
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, env={"PATH": ""}) as interrupted:
        assert select.select([interrupted.stdout], [], [], 12)[0]
        assert interrupted.stdout.readline() == b"PAUSED RestoreStaged\n"
        interrupted.kill()
        interrupted.wait(timeout=5)
    staged = backup / "echo.migration-pending"
    assert staged.read_bytes() == original
    assert not (backup / "echo.sqlite").exists() and not (runtime / "echo.sqlite").exists()
    imported = migrate("echo-tui-import")
    assert not staged.exists()
    assert imported == migrate("echo-tui-import")
    assert imported["digest"] == sha256(original).hexdigest()
    assert (backup / "echo.sqlite").read_bytes() == original
    assert not (runtime / "state.json").exists()
    with supervisor() as call:
        assert call("start")["healthy"]
        migrate("echo-tui-return", "workspace lease is already held")
        until = time.monotonic() + 10
        while not (runtime / "state.json").exists():
            assert time.monotonic() < until
            time.sleep(.05)
        assert call("stop")["running"] is False
    accepted = rows(runtime / "echo.sqlite")
    assert len(accepted) > len(history) and accepted[:len(history)] == history
    (backup / "echo.sqlite").write_bytes(b"changed")
    migrate("echo-tui-return", "source or backup drift")
    assert not (returned / "echo.sqlite").exists()
    (backup / "echo.sqlite").write_bytes(original)
    (returned / "echo.sqlite").write_bytes(b"conflict")
    migrate("echo-tui-return", "divergent database destination")
    assert (returned / "echo.sqlite").read_bytes() == b"conflict"
    (returned / "echo.sqlite").unlink()
    restored = migrate("echo-tui-return")
    assert restored == migrate("echo-tui-return")
    assert rows(returned / "echo.sqlite") == accepted
    assert not (returned / "state.json").exists()
    previous(returned, program, manifest, accepted)
    after = rows(returned / "echo.sqlite")
    assert len(after) > len(accepted) and after[:len(accepted)] == accepted
    assert source.read_bytes() == original and (legacy / "state.json").read_bytes() == retired
    assert (backup / "echo.sqlite").read_bytes() == original
    shutil.rmtree(root)
    print(json.dumps(dict(ok=True, service="echo-tui", imported=len(history), returned=len(accepted),
                          previousOwnerRows=len(after), refusals=4, previousOwnerReadback=True, interruptedImportRecovered=True, qualified=False)))
except BaseException:
    print("Retained private Echo TUI rehearsal", root, file=sys.stderr)
    raise
