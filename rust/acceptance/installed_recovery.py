"""Linux-only, disposable launcher tree and private tmux session."""
import hashlib
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import time


def require(condition, label):
    if not condition:
        raise ValueError(label)


def children(pid):
    tasks = Path(f"/proc/{pid}/task")
    for attempt in range(5):
        if attempt:
            time.sleep(.002)
        before = sorted(tasks.iterdir())
        require(tasks / str(pid) in before, "missing task leader")
        observed = set()
        try:
            for task in before:
                for item in (task / "children").read_text().split():
                    require(item.isascii() and item.isdecimal() and int(item) > 0,
                            "invalid child pid")
                    observed.add(int(item))
        except FileNotFoundError:
            # A short-lived thread can exit between enumeration and open.
            # Never merge a partial result with a later sample.
            continue
        if before == sorted(tasks.iterdir()):
            return observed
    raise ValueError("unstable task membership")


class Custody:
    """Keep handles for exit observation even after the launcher has gone."""

    def __init__(self, timeout=10):
        self.timeout = timeout
        self.handles = {}

    def hold(self, pid, role, image):
        require(type(pid) is int and pid > 1 and role not in self.handles, "process identity")
        descriptor = os.pidfd_open(pid)
        self.handles[role] = descriptor
        with open(f"/proc/{pid}/exe", "rb") as handle:
            actual = hashlib.file_digest(handle, "sha256").hexdigest()
        require(actual == image, "image identity")
        return descriptor

    def __enter__(self):
        return self

    def __exit__(self, *_):
        try:
            with selectors.DefaultSelector() as selector:
                for role, handle in self.handles.items():
                    selector.register(handle, selectors.EVENT_READ, role)
                until = time.monotonic() + self.timeout
                while selector.get_map():
                    remaining = until - time.monotonic()
                    require(remaining > 0, "live owned descendant")
                    for key, _ in selector.select(remaining):
                        selector.unregister(key.fd)
        finally:
            for handle in self.handles.values():
                os.close(handle)


def worker(owner, event, hashes, custody, service, replacement=False):
    pid = event["pid"]
    gates = children(owner.pid)
    require(len(gates) == 1, "gateway count")
    gateway = gates.pop()
    if not replacement:
        custody.hold(gateway, "gateway", hashes["lasso-gateway"])
        candidates = children(gateway) - {pid}
        require(len(candidates) == 1, "custodian count")
        parent = candidates.pop()
        custody.hold(parent, "custodian", hashes["lasso-process-custodian"])
        require(service in children(parent), "service ancestry")
        custody.hold(service, "service", hashes["fixture"])
        require(parent in children(gateway) and service in children(parent), "custody changed")
    require(pid in children(gateway), "worker ancestry")
    descriptor = custody.hold(pid, "replacement" if replacement else "worker", hashes["lasso-api"])
    require(owner.poll() is None and gateway in children(owner.pid) and
            pid in children(gateway), "owner changed")
    return descriptor


def recover(home, env, api, token, owner, first, event, hashes, continuity, custody, service, *, routes=None):
    tmux = ["/usr/bin/tmux", "-S", str(home / "term.sock"), "-f", "/dev/null"]

    def tm(*args, allow_gone=False):
        result = subprocess.run([*tmux, *args], capture_output=True, cwd=home, timeout=6,
                                env=dict(env, SERVICE_LASSO_API_TOKEN=token, LC_ALL="C.UTF-8",
                                         LANG="C.UTF-8", TERM="xterm-256color"))
        if result.returncode and allow_gone and not (home / "term.sock").exists():
            return ""
        require(result.returncode == 0, "private terminal")
        return result.stdout.decode()

    def pane():
        return int(tm("display-message", "-p", "-t", "proof", "#{pane_pid}").strip())

    def uptime(previous):
        until = time.monotonic() + 18
        while time.monotonic() < until:
            frame = tm("capture-pane", "-p", "-t", "proof")
            match = re.search(r"│ +Uptime +(\d+)s +│", frame)
            if (match and int(match[1]) > previous and api in frame and
                    "Native Demo" in frame and "RUST · CORE" in frame and
                    re.search(r"› +demo +● +healthy\b", frame) and
                    re.search(r"Current +● +1 healthy\b", frame)):
                return int(match[1])
            time.sleep(.2)
        raise ValueError("live TUI refresh")

    try:
        command = [str(home / "tui")] if routes is None else [str(routes["launcher"]), "tui"]
        tm("new-session", "-d", "-x", "160", "-y", "45", "-s", "proof",
           *command, "--api", api, "--token-env", "SERVICE_LASSO_API_TOKEN")
        leader = pane()
        before = uptime(0)
        original = leader
        image = home / "tui"
        if routes is not None:
            custody.hold(leader, "client-launcher", hashes["launcher"])
            require(os.path.samefile(f"/proc/{leader}/exe", routes["launcher"]), "launcher identity")
            owned = children(leader)
            require(len(owned) == 1, "terminal child count")
            original, image = owned.pop(), routes["image"]
        custody.hold(original, "terminal", hashes["tui"])

        def confirm_terminal():
            require(pane() == leader and os.path.samefile(f"/proc/{original}/exe", image),
                    "terminal replacement")
            if routes is not None:
                require(children(leader) == {original}, "terminal ancestry")

        confirm_terminal()
        handle = worker(owner, first, hashes, custody, service)
        signal.pidfd_send_signal(handle, signal.SIGKILL)
        replacement = event(owner)
        require(replacement["event"] == "recovered" and replacement["epoch"] > first["epoch"]
                and replacement["pid"] != first["pid"], "worker replacement")
        worker(owner, replacement, hashes, custody, service, replacement=True)
        continuity()
        # Observe a second display change entirely after verified replacement.
        uptime(uptime(before))
        confirm_terminal()
    finally:
        tm("kill-server", allow_gone=True)
