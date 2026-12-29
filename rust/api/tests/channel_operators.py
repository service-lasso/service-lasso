"""Installed Linux catalog clients. Only the controller has a tool search path."""
import hashlib
import json
import os
from pathlib import Path
import secrets
import shlex
import subprocess
import time

from recovery import check_cli, live_uptime, require


def pin(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Operators:
    def __init__(self, cli, tui, home, admin, api, bins):
        self.cli, self.tui = Path(cli).resolve(strict=True), Path(tui).resolve(strict=True)
        self.home, self.admin, self.api = str(home), admin, api
        self.socket = "channel-" + secrets.token_hex(12)
        self.observed = []
        self.pane = None
        self.files = {"@cli": self.cli, "@tui": self.tui,
                      **{key: bins / key for key in ("lasso-gateway", "lasso-api", "lasso-process-custodian")}}
        self.initial = self.identities()

    def identities(self):
        return {key: pin(path) for key, path in self.files.items()}

    def tm(self, *args):
        cmd = ["tmux", "-f", "/dev/null", "-L", self.socket, *args]
        result = subprocess.run(cmd, timeout=6, text=True, capture_output=True,
                                env=dict(PATH=os.defpath, HOME=self.home, TERM="xterm-256color",
                                         SERVICE_LASSO_API_TOKEN=self.admin))
        require(self.admin not in result.stdout + result.stderr, "credential disclosure")
        if args[0] == "kill-server":
            check = subprocess.run(cmd[:-1] + ["has-session", "-t", "proof"], timeout=6,
                                   capture_output=True, env=dict(PATH=os.defpath, HOME=self.home))
            require(check.returncode == 1, "terminal shutdown unconfirmed")
        else:
            require(result.returncode == 0, "terminal command failed")
        return result.stdout

    def pid(self):
        return int(self.tm("display-message", "-p", "-t", "proof", "#{pane_pid}").strip())

    def start(self):
        self.tm("new-session", "-d", "-x", "160", "-y", "45", "-c", self.home, "-s", "proof",
                "export PATH=; exec " + shlex.quote(str(self.tui)) + " --api " + shlex.quote(self.api)
                + " --token-env SERVICE_LASSO_API_TOKEN")
        self.pane = self.pid()

    def probe(self, stage):
        command = ["operator", "detail", "demo"]
        child = subprocess.run([self.cli, "--core-url", self.api, *command, "--json"], cwd=self.home,
                               env=dict(PATH="", HOME=self.home, SERVICE_LASSO_CORE_TOKEN=self.admin),
                               text=True, capture_output=True, timeout=10)
        require(child.returncode == 0 and self.admin not in child.stdout + child.stderr, "CLI read refused")
        check_cli(command, json.loads(child.stdout))
        deadline = time.monotonic() + 16
        # An already visible frame can predate the transition. Require a new sample.
        previous = self.observed[-1][1] if self.observed else 0
        visible = live_uptime(self.tm("capture-pane", "-p", "-t", "proof"), self.api)
        while time.monotonic() < deadline:
            value = live_uptime(self.tm("capture-pane", "-p", "-t", "proof"), self.api,
                                max(previous, visible or 0))
            if value:
                require(self.pane == self.pid() and self.initial == self.identities(), "operator replaced")
                self.observed.append((stage, value))
                return
            time.sleep(.2)
        raise AssertionError("no fresh live TUI observation")

    def close(self):
        self.tm("kill-server")
        if self.pane is not None:
            deadline = time.monotonic() + 6
            while time.monotonic() < deadline and Path(f"/proc/{self.pane}").exists():
                time.sleep(.1)
            require(not Path(f"/proc/{self.pane}").exists(), "terminal process shutdown unconfirmed")
