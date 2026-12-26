"""Linux-only, disposable launcher tree and private tmux session."""
import hashlib
import os
from pathlib import Path
import re
import signal
import subprocess
import time


def require(condition, label):
    if not condition:
        raise ValueError(label)


def children(pid):
    return {int(item) for file in Path(f"/proc/{pid}/task").glob("*/children")
            for item in file.read_text().split()}


def worker(owner, event, hashes):
    pid = event["pid"]
    require(type(pid) is int and pid > 1, "worker identity")
    descriptor = os.pidfd_open(pid)
    try:
        gates = children(owner.pid)
        require(len(gates) == 1, "gateway count")
        gateway = gates.pop()
        require(pid in children(gateway), "worker ancestry")
        for process, image in ((pid, "lasso-api"), (gateway, "lasso-gateway")):
            with open(f"/proc/{process}/exe", "rb") as handle:
                actual = hashlib.file_digest(handle, "sha256").hexdigest()
            require(actual == hashes[image], "image identity")
        require(owner.poll() is None and gateway in children(owner.pid) and
                pid in children(gateway), "owner changed")
        return descriptor
    except BaseException:
        os.close(descriptor)
        raise


def recover(home, env, api, token, owner, first, event, hashes, continuity):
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
        tm("new-session", "-d", "-x", "160", "-y", "45", "-s", "proof",
           str(home / "tui"), "--api", api, "--token-env", "SERVICE_LASSO_API_TOKEN")
        original = pane()
        before = uptime(0)
        require(os.path.samefile(f"/proc/{original}/exe", home / "tui"), "direct terminal")
        handle = worker(owner, first, hashes)
        try:
            signal.pidfd_send_signal(handle, signal.SIGKILL)
        finally:
            os.close(handle)
        replacement = event(owner)
        require(replacement["event"] == "recovered" and replacement["epoch"] > first["epoch"]
                and replacement["pid"] != first["pid"], "worker replacement")
        os.close(worker(owner, replacement, hashes))
        continuity()
        # Observe a second display change entirely after verified replacement.
        uptime(uptime(before))
        require(os.path.samefile(f"/proc/{original}/exe", home / "tui") and pane() == original, "terminal replacement")
    finally:
        tm("kill-server", allow_gone=True)
