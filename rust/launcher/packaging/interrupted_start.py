"""Linux x64 installed Rust startup interruption. No live services or stored tokens."""
import argparse
import contextlib
import ctypes
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import secrets
import select
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit

from qualify import verify, decode


def require(value, reason):
    if not value:
        raise ValueError(reason)


def request(api, token, path, body=None):
    parsed = urlsplit(api)
    require(parsed.scheme == "http" and parsed.hostname == "127.0.0.1"
            and parsed.port and not parsed.username and not parsed.password, "unexpected API")
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", parsed.port, timeout=5)) as c:
        c.request("GET" if body is None else "POST", path, None if body is None else json.dumps(body),
                  {"x-service-lasso-admin-token": token, "content-type": "application/json"})
        response = c.getresponse()
        require(response.status == 200, "HTTP contract " + path)
        data = decode(response.read(1 << 20))
        if path.startswith("/api/operator/v2/"):
            require(data["contractVersion"] == "service-lasso-operator.v2", "operator envelope")
            return data["data"]
        return data


def enable(call):
    base = "/api/operator/v2/runtime/"
    available = call(base + "availability?actions=extended")
    plan = call(base + "preview", {"actionId": "runtime_set_autostart",
                                   "expectedRevision": available["runtimeRevision"], "autostart": True})
    require(plan["actionId"] == "runtime_set_autostart" and plan["targets"] == [], "unexpected plan")
    body = {key: plan[key] for key in ("actionId", "planId", "expectedRevision")}
    body.update(idempotencyKey=secrets.token_hex(16), confirmationId=plan["confirmation"]["id"],
                confirmationResponse=plan["confirmation"]["phraseKey"])
    result = call(base + "execute", body)
    require(result["kind"] == "accepted" and result["operation"]["status"] == "succeeded",
            "autostart not confirmed")


def empty():
    """Reap exited children. ECHILD is the only proof that the tree is gone."""
    while True:
        try:
            if os.waitpid(-1, os.WNOHANG)[0] == 0:
                return False
        except ChildProcessError:
            return True


def drain():
    # This dedicated subreaper launches only one foreground owner at a time.
    # After waiting for it, every remaining direct child belongs to that trial.
    deadline = time.monotonic() + 8
    forced = False
    while not empty():
        require(time.monotonic() < deadline, "unconfirmed descendant cleanup")
        for file in Path("/proc/self/task").glob("*/children"):
            try:
                children = file.read_text().split()
            except FileNotFoundError:
                continue
            for pid in map(int, children):
                try:
                    fd = os.pidfd_open(pid)
                    try:
                        stat = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
                        require(int(stat[1]) == os.getpid(), "unexpected child parent")
                        if stat[0] != "Z":
                            signal.pidfd_send_signal(fd, signal.SIGKILL)
                            forced = True
                    finally:
                        os.close(fd)
                except (FileNotFoundError, ProcessLookupError):
                    continue
        time.sleep(.01)
    return forced


class CleanupTimeout(Exception):
    pass


@contextlib.contextmanager
def owner(argv, home, env, timeout=18):
    require(empty(), "dedicated proof process required")
    with subprocess.Popen(argv, cwd=home, env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
        try:
            yield child
        finally:
            timed_out = False
            if child.poll() is None:
                child.stdin.close()
                try:
                    child.wait(timeout=timeout)
                except subprocess.TimeoutExpired:
                    timed_out = True
                    child.kill()
                    child.wait()
            forced = drain()
            if timed_out and forced:
                raise CleanupTimeout("launcher and descendants required forced cleanup")
            require(not timed_out and not forced, "unexpected forced cleanup")


def observe(child, env, initial):
    result = queue.Queue()

    def read():
        buf = b""
        while len(buf) < 65536:
            line = child.stdout.readline(65536)
            if not line:
                break
            buf += line
            try:
                result.put(decode(buf))
                return
            except json.JSONDecodeError:
                continue
        result.put(None)

    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    doc = result.get(timeout=20)
    reader.join(timeout=1)
    require(isinstance(doc, dict), "missing startup document")
    if initial:
        require(doc["ok"] is True and doc["outcome"] == "started", "initial startup")
        api = doc["apiUrl"]
    else:
        require(doc["event"] == "ready", "opt-out readiness")
        api = doc["api"]

    def call(path, body=None):
        return request(api, env["SERVICE_LASSO_API_TOKEN"], path, body)

    if initial:
        enable(call)
    require(call("/api/runtime/settings/startup")["startup"]["autostart"] is True,
            "durable preference changed")
    require(call("/api/dashboard")["summary"]["servicesRunning"] == 0, "unexpected service")
    child.stdin.close()
    require(child.wait(timeout=15) == 0 and not completed_output(child).strip(), "unclean owner stop")


def completed_output(child):
    os.set_blocking(child.stdout.fileno(), False)
    data = child.stdout.read(65537)
    require(data is not None and len(data) <= 65536 and child.stdout.read(1) == b"",
            "unclosed or oversized startup output")
    return data


@contextlib.contextmanager
def gateway(launcher, expected):
    children = {int(pid) for file in Path(f"/proc/{launcher}/task").glob("*/children")
                for pid in file.read_text().split()}
    require(len(children) == 1, "unexpected foreground child")
    pid, = children
    fd = os.pidfd_open(pid)
    try:
        poll = select.poll()
        poll.register(fd, select.POLLIN)
        proc = Path("/proc") / str(pid)
        require(hashlib.sha256((proc / "exe").read_bytes()).digest() == expected
                and int((proc / "stat").read_text().split()[3]) == launcher and not poll.poll(0),
                "live installed gateway required")
        yield fd
        require(any(flags & select.POLLIN for _, flags in poll.poll(0)), "gateway survived launcher")
    finally:
        os.close(fd)


def verify_stop(code, output, elapsed):
    require(code == 1 and 0 <= elapsed < 2.5, "wrong status or slow interruption")
    value = decode(output)
    require(value["action"] == "start" and value["ok"] is False and value["outcome"] == "blocked"
            and value["apiReachable"] is False and value["schema"] == "service-lasso.workspace-lifecycle.v1"
            and value["blockers"] == ["runtime:launch_unconfirmed"] and value["apiUrl"] is None
            and value["ownerPid"] is None and value["instanceId"] is None, "unexpected startup result")

def wait_probe(child, marker):
    deadline = time.monotonic() + 15
    while not marker.is_file() or not marker.stat().st_size:
        require(child.poll() is None and time.monotonic() < deadline, "probe not observed")
        time.sleep(.01)
    require(marker.read_bytes() == b"requested", "invalid probe witness")


def vacant(port):
    with socket.socket() as probe:
        probe.settimeout(1)
        require(probe.connect_ex(("127.0.0.1", port)) != 0, "listener survived")


def trial(home, exe, fixture, expected):
    services = home / "services"
    demo = services / "demo"
    demo.mkdir(parents=True)
    marker = home / "requested"
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    manifest = {"id": "demo", "name": "Demo", "autostart": True, "executable": str(fixture),
                "args": ["stall-http", str(port), str(marker)], "ports": {"service": port},
                "healthchecks": [{"type": "http", "url": "http://127.0.0.1:${SERVICE_PORT}/health",
                                  "timeout": 5000, "start_period": 350, "interval": 4000, "retries": 2}]}
    (demo / "service.json").write_text(json.dumps(manifest))
    staging = home / "staging"
    staging.mkdir(mode=0o700)
    env = {"HOME": str(home), "TMPDIR": str(staging), "PATH": "", "SERVICE_LASSO_PORT": "0",
           "SERVICE_LASSO_API_TOKEN": secrets.token_hex(24), "LASSO_OBSERVER_TOKEN": secrets.token_hex(24)}
    roots = ["--workspace-root", str(home / "workspace"), "--services-root", str(services)]
    start = [exe, "start", *roots, "--json"]
    with owner(start, home, env) as child:
        observe(child, env, True)
    times = {}
    for mode in ("eof", "sigterm"):
        require(not marker.exists(), "unexpected pre-existing probe")
        with owner(start, home, env) as child:
            wait_probe(child, marker)
            with gateway(child.pid, expected):
                begin = time.monotonic()
                if mode == "eof":
                    child.stdin.close()
                else:
                    child.terminate()
                code = child.wait(timeout=12)
                elapsed = time.monotonic() - begin
                verify_stop(code, completed_output(child), elapsed)
                times[mode] = round(1000 * elapsed)
        vacant(port)
        marker.unlink()
        with owner([exe, "serve", "--noautostart", *roots], home, env) as child:
            observe(child, env, False)
        require(not marker.exists() and not any(staging.iterdir()), "opt-out spawned or staging retained")
    # A stopped gateway cannot consume EOF. Prove that the failure path
    # also drains the actual stalled service after its launcher is killed.
    injected = False
    try:
        with owner(start, home, env, timeout=.3) as child:
            wait_probe(child, marker)
            with gateway(child.pid, expected) as fd:
                signal.pidfd_send_signal(fd, signal.SIGSTOP)
                injected = True
                raise TimeoutError("injected stall")
    except CleanupTimeout:
        require(injected and empty(), "timeout did not drain original descendants")
    else:
        raise ValueError("missing forced cleanup")
    vacant(port)
    return times


def main():
    parser = argparse.ArgumentParser()
    for name in ("directory", "fixture", "version", "source-revision", "archive-sha256"):
        parser.add_argument("--" + name, type=Path if name in ("directory", "fixture") else str, required=True)
    args = parser.parse_args()
    require(sys.platform == "linux" and os.uname().machine == "x86_64", "Linux x64 only")
    held = verify(args.directory, args.version, args.source_revision, "linux-x64", args.archive_sha256)
    fixture = args.fixture.resolve(strict=True)
    # PR_SET_CHILD_SUBREAPER applies only to this standalone proof process.
    require(ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) == 0, "subreaper unavailable")
    home = Path(tempfile.mkdtemp(prefix="launcher-stop-", dir=Path.home())).resolve()
    try:
        installed = home / "installed"
        installed.mkdir(mode=0o700)
        for name, (raw, mode) in held.items():
            path = installed / name
            path.write_bytes(raw)
            path.chmod(mode)
        times = trial(home, installed / "service-lasso", fixture, hashlib.sha256(held["lasso-gateway"][0]).digest())
        require(all((installed / k).read_bytes() == v[0] for k, v in held.items()), "installed bytes changed")
    except BaseException:
        print("Retained interruption trial", home, file=sys.stderr)
        raise
    shutil.rmtree(home)
    print(json.dumps({"archiveSha256": args.archive_sha256, "sourceRevision": args.source_revision,
                      "target": "linux-x64", "elapsedMs": times, "forcedCleanupControl": True, "qualified": False}))


if __name__ == "__main__":
    main()
