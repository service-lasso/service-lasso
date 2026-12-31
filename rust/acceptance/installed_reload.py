"""#2546 · Actual pinned Rust packages, disposable keyboard reload only."""
import http.client
import json
import os
import signal
import select
import time
import platform
from installed_recovery import Custody, children, worker
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile

from installed_rust import LIMIT, decode, digest, read, ready, require, same, verify
from installed_suite import stage


def get_test_sources(directory, repo, revision):
    require(repo.is_absolute() and len(revision) == 40, "test checkout")
    for name in ("reload_core.py", "service_mutations.py", "pty_screen.py"):
        source = subprocess.run(["git", "--no-replace-objects", "-C", repo, "cat-file", "blob",
                                 f"{revision}:rust/tests/{name}"], check=True,
                                capture_output=True, timeout=10).stdout
        require(0 < len(source) < 262144, "terminal test source")
        (directory / name).write_bytes(source)


def request(port, admin, path, body=None):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        headers = {"Authorization": "Bearer " + admin, "Content-Type": "application/json"}
        client.request("POST" if body else "GET", path,
                       json.dumps(body) if body else None, headers)
        result = client.getresponse()
        raw = result.read(1048577)
        require(result.status == 200 and len(raw) <= 1048576 and admin.encode() not in raw,
                "reload HTTP response")
        return decode(raw)
    finally:
        client.close()


def keyboard(args, home, env, custody, image, observe=None):
    # A new session bounds cleanup to this disposable test and its terminal.
    proc = subprocess.Popen(args, cwd=home, env=env, start_new_session=True,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        until = time.monotonic() + 10
        while time.monotonic() < until:
            # WNOWAIT keeps even an exited session leader unreaped: its PID
            # cannot be recycled before an unobserved group is drained.
            exited = os.waitid(os.P_PID, proc.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
            if exited is not None:
                raise ValueError("unobserved terminal")
            pids = children(proc.pid)
            if pids:
                pid, = pids
                if os.path.samefile(f"/proc/{pid}/exe", args[-1]):
                    custody.hold(pid, "terminal", image)
                    break
            time.sleep(.01)
        else:
            raise ValueError("unobserved terminal")
        if observe is not None:
            observe()
        stdout, stderr = proc.communicate(timeout=45)
        # A clean driver must have already reaped its own terminal.
        require(select.select([custody.handles["terminal"]], [], [], 1)[0],
                "terminal outlived controller")
        return subprocess.CompletedProcess(args, proc.returncode, stdout, stderr)
    finally:
        try:
            if "terminal" not in custody.handles:
                # The leader has never been reaped on this path, so this
                # process-group ID cannot have been recycled.
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                proc.wait(timeout=10)
            elif proc.returncode is None:
                # No wait/poll has reaped the leader, so group identity is
                # still pinned even if it exited since the last observation.
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                proc.wait(timeout=10)
        finally:
            proc.stdout.close()
            proc.stderr.close()
            # A dead group leader no longer pins its numeric identifier.
            # Kill only the observed terminal via its held process handle.
            handle = custody.handles.get("terminal")
            if handle is not None and not select.select([handle], [], [], 0)[0]:
                try:
                    signal.pidfd_send_signal(handle, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                raise ValueError("forced terminal cleanup")


def require_live(handle):
    require(not select.select([handle], [], [], 0)[0], "original service exited")


def visit(root, installed, tui, fixture, cols, rows, hashes, earlier, custody):
    home = root / str(cols)
    home.mkdir(mode=0o700)
    (home / "tmp").mkdir(mode=0o700)
    work, services = home / "workspace", home / "services"
    reload_action = dict(mode="command", nativeSubcommandsSha256=digest(read(fixture, LIMIT)),
                         requiresConfirmation=True, args=["task-next"], timeoutSeconds=20,
                         requiredState="running")
    for name in ("demo", "missing"):
        folder = services / name
        folder.mkdir(parents=True)
        manifest = dict(id=name, name=name, executable=str(fixture), args=["sleep"])
        if name == "demo":
            manifest["actions"] = dict(reload=reload_action)
        (folder / "service.json").write_text(json.dumps(manifest))
    env = dict(PATH="", HOME=str(home), TMPDIR=str(home / "tmp"))
    admin = secrets.token_hex(32)
    owner = subprocess.Popen(
        [installed / "service-lasso", "serve", "--noautostart", "--services-root",
         services, "--workspace-root", work], cwd=home, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=dict(env, SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=secrets.token_hex(32),
                 LASSO_MCP_READ_TOKEN=secrets.token_hex(32)))
    try:
        api, port, first = ready(owner)
        custody.hold(owner.pid, "launcher", hashes["service-lasso"])
        prior = request(port, admin, "/api/services/missing/start", {"confirm": True})
        worker(owner, first, hashes, earlier, prior["state"]["pid"])
        path = "/api/operator/v2/services/missing/lifecycle-availability"
        grants = request(port, admin, path)["data"]["mutationBindings"]
        missing, = [b for b in grants if b["actionId"] == "service_reload"]
        require(missing["availability"]["available"] is False and
                missing["availability"]["reasonCode"] == "dependency_blocked",
                "undeclared action")
        request(port, admin, "/api/services/missing/stop", {"confirm": True})
        pid = request(port, admin, "/api/services/demo/start", {"confirm": True})["state"]["pid"]
        require(type(pid) is int and pid > 0, "actual supervised owner")
        worker(owner, first, hashes, custody, pid)
        runs = work / ".service-lasso/native-state/services/run/demo"
        run, = [p for p in runs.iterdir() if len(p.name) == 64 and p.is_dir()]
        data = run / "data"
        with (data / "first").open("xb") as output:
            output.write(b"ok")
        require(not (data / "effects").exists(), "unexpected prior effect")
        trial = keyboard(
            [sys.executable, "-E", "-B", "-s", root / "reload_core.py", tui],
            home=home, custody=custody, image=hashes["tui"],
            env=dict(env, RELOAD_TEST_ORIGIN=api, RELOAD_TEST_ADMIN_TOKEN=admin,
                     RELOAD_TEST_SERVICE="demo", RELOAD_TEST_COLUMNS=str(cols),
                     RELOAD_TEST_ROWS=str(rows)))
        require(trial.returncode == 0 and not trial.stderr and len(trial.stdout) < 4096,
                "keyboard journey")
        expected = dict(action="service_reload", status="succeeded", executePosts=1,
                        nativeKeyboard=True, terminalRestored=True, columns=cols, rows=rows)
        require(same(decode(trial.stdout), expected), "keyboard receipt")
        after = request(port, admin, "/api/dashboard/services/demo")
        require(after["service"]["runtimeHealth"]["pid"] == pid, "owner changed")
        require(read(data / "effects", 16) == b"x", "expected exactly one append")
        require_live(custody.handles["service"])
        request(port, admin, "/api/services/demo/stop", {"confirm": True})
    finally:
        owner.stdin.close()
        try:
            require(owner.wait(timeout=25) == 0, "unconfirmed shutdown")
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=10)
            raise
        finally:
            owner.stdout.close()
    require(read(data / "effects", 16) == b"x", "expected exactly one append")
    return dict(expected, stableOwner=True, effects=1, closed=True, undeclaredDenied=True)


def run(pins, repo):
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "host")
    require(sys.flags.optimize == 0, "assertions required")
    root = Path(tempfile.mkdtemp(prefix="installed-reload-", dir=Path.home())).resolve()
    try:
        tui = stage(pins["tui"], root)
        pair = pins["releases"]["current"]
        installed = root / "bin"
        installed.mkdir(mode=0o700)
        fixture = "lasso-process-fixture"
        pin = pins["fixtures"][fixture]
        binary = read(Path(pin["path"]), LIMIT)
        require(digest(binary) == pin["sha256"] and binary[:6] == b"\x7fELF\x02\x01"
                and binary[18:20] == b"\x3e\0", "pinned native fixture")
        payload = verify(pair) | {fixture: binary}
        for name, data in payload.items():
            path = installed / name
            with path.open("xb") as stream:
                stream.write(data)
            path.chmod(0o400 if name.endswith(".json") else 0o500)
        get_test_sources(root, repo, pins["tui"]["revision"])
        results = []
        for cols, rows in [(80, 24), (120, 36)]:
            hashes = {k: digest(v) for k, v in payload.items()}
            hashes.update(fixture=digest(binary), tui=tui["sha256"])
            with Custody() as earlier, Custody() as custody:
                result = visit(root, installed, Path(tui["path"]), installed / fixture,
                               cols, rows, hashes, earlier, custody)
            results.append(result)
            require(all(read(installed / k, LIMIT) == v for k, v in payload.items())
                    and digest(read(Path(tui["path"]), LIMIT)) == tui["sha256"], "changed image")
    except BaseException:
        print("Retained private reload trial", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return dict(qualified=False, scope="linux-x64-installed-reload", runs=results,
                coreArchive=pair["core"]["sha256"], tuiArchive=pins["tui"]["sha256"],
                processFixture=digest(binary))


if __name__ == "__main__":
    require(len(sys.argv) == 3, "trusted pins and TUI repository required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536)), Path(sys.argv[2]))))
