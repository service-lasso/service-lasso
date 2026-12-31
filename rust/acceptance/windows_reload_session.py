"""ConPTY Session adapter for the pinned TUI reload_core keyboard proof."""
import os
from pathlib import Path
import select
import socket
import time

from winpty.enums import Backend
from winpty.ptyprocess import PtyProcess
from pty_screen import rendered_screen
from windows_process_handles import Held, child, parents
from windows_terminal_diagnostics import framing


class ObservationDeadline(ValueError):
    def __init__(self, label, data):
        super().__init__("terminal deadline " + label)
        self.framing = framing(data)


def abandon(proc):
    # Never invoke pywinpty's PID-based forced termination on an unverified
    # process. Closing transport is failure cleanup, not proof of exit.
    proc.closed = True
    try:
        proc.pty.cancel_io()
    except Exception:
        pass
    for item in (proc.fileobj, proc._server):
        try:
            item.close()
        except Exception:
            pass
    proc._thread.join(timeout=2)


class Session:
    def __init__(self, server, size, token):
        self.size, self.token, self.data = size, token, bytearray()
        self.closed, self.held, self.terminal = False, None, None
        root = Path(os.environ["WIN_RELOAD_HOME"])
        launcher = Path(os.environ["WIN_RELOAD_LAUNCHER"])
        image = Path(os.environ["WIN_RELOAD_TUI"])
        env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
        config = Path(os.environ.get("WIN_RELOAD_CONFIG_HOME", str(root)))
        if not config.is_absolute() or not config.is_dir() or not config.resolve().is_relative_to(root.resolve()):
            raise ValueError("generated terminal config")
        env.update(PATH="", HOME=str(root), USERPROFILE=str(root), APPDATA=str(config),
                   LOCALAPPDATA=str(config), TEMP=str(root), TMP=str(root), TERM="xterm-256color",
                   SERVICE_LASSO_API_TOKEN=token)
        self.proc = PtyProcess.spawn([str(launcher), "tui", "--api", f"http://127.0.0.1:{server.server_port}",
                                      "--no-mouse"], cwd=str(root), env=env,
                                     dimensions=(size[1], size[0]), backend=Backend.ConPTY)
        try:
            self.held = Held(self.proc.pid, launcher, os.environ["WIN_RELOAD_LAUNCHER_SHA"])
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                if self.held.exited(0):
                    raise ValueError("launcher exited before terminal identity")
                pids = [pid for pid, ppid in parents().items() if ppid == self.held.pid]
                if len(pids) == 1:
                    try:
                        self.terminal = child(self.held, pids[0], image, os.environ["WIN_RELOAD_TUI_SHA"])
                        break
                    except (OSError, ValueError):
                        pass
                time.sleep(.02)
            if self.terminal is None:
                raise ValueError("native terminal identity unavailable")
            self.proc.fileobj.settimeout(.1)
            if os.environ.get("WIN_RELOAD_HOLD") == "1":
                # The parent replaces the verified worker only after the same
                # held terminal has rendered its connected service frame.
                self.text("demo")
                self.text("Current")
                os.write(1, b"TERMINAL_READY\n")
                import sys
                if sys.stdin.buffer.readline(32) != b"RESUME\n":
                    raise ValueError("recovery handshake")
        except BaseException:
            abandon(self.proc)
            if self.terminal:
                self.terminal.close()
            if self.held:
                self.held.close()
            raise

    def pump(self, seconds=.1):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            readable, _, _ = select.select([self.proc.fileobj], [], [], min(.03, max(0, deadline-time.monotonic())))
            if readable:
                try:
                    block = self.proc.fileobj.recv(65536)
                except (socket.timeout, BlockingIOError):
                    continue
                if not block:
                    break
                if len(self.data) + len(block) > 8 * 1024 * 1024:
                    raise ValueError("terminal capture limit")
                self.data.extend(block)
        if self.token.encode() in self.data:
            raise ValueError("terminal credential disclosure")

    def wait(self, predicate, label="predicate"):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            self.pump()
            if predicate():
                return
            if not self.proc.isalive() or self.terminal.exited(0):
                raise ValueError("terminal exited before observation")
        raise ObservationDeadline(label, self.data)

    def text(self, value):
        labels = {"demo": "demo", "Current": "current", "Reload": "reload",
                  "Type the exact": "confirmation-prompt", "succeeded": "succeeded",
                  "Fresh Core inventory": "fresh-inventory"}
        self.wait(lambda: value in "\n".join(rendered_screen(self.data, *self.size)),
                  labels.get(value, "confirmation-phrase"))
        if value == "Reload":
            self.wait(lambda: "demo · Actions" in "\n".join(rendered_screen(self.data, *self.size)),
                      "selected-demo")

    def send(self, value):
        self.proc.write(value.decode("utf-8"))
        self.pump(.12)

    def close(self, key=b"\x03"):
        if self.closed:
            return
        self.closed = True
        clean = False
        try:
            self.send(key)
            deadline = time.monotonic() + 10
            while self.proc.isalive() and time.monotonic() < deadline:
                self.pump(.05)
            if self.proc.isalive():
                raise ValueError("terminal exit deadline")
            waited = self.proc.wait()
            self.pump(.2)
            if (waited != 0 or self.proc.exitstatus != 0 or not self.held.exited(1000)
                    or not self.terminal.exited(1000) or b"\x1b[?1049l" not in self.data):
                raise ValueError("terminal exit or restoration")
            self.proc.close(force=False)
            if self.proc._thread.is_alive():
                self.proc.pty.cancel_io()
            self.proc.fileobj.close()
            self.proc._server.close()
            self.proc._thread.join(timeout=2)
            if self.proc._thread.is_alive():
                raise ValueError("ConPTY reader did not join")
            clean = True
        finally:
            if not clean:
                abandon(self.proc)
            self.terminal.close()
            self.held.close()
