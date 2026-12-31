"""Keep one installed ConPTY client through a supervised gateway outage."""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import threading
import time
import types
from urllib.parse import urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(os.environ["WIN_RELOAD_HOME"]) / "tui-tests"))
from windows_reload_session import Session


def require(value, reason):
    if not value:
        raise ValueError(reason)


def main():
    origin = urlsplit(os.environ["RELOAD_TEST_ORIGIN"])
    require(origin.scheme == "http" and origin.hostname == "127.0.0.1" and origin.port
            and not (origin.path or origin.query or origin.fragment or origin.username or origin.password), "origin")
    token = os.environ["RELOAD_TEST_ADMIN_TOKEN"]
    require(bool(token), "token")
    lock = threading.Lock()
    counts = {"ok": 0, "lost": 0}
    class Relay(BaseHTTPRequestHandler):
        def log_message(self, *_): pass
        def do_GET(self):
            bearer = self.headers.get("Authorization", "")
            local = self.headers.get("X-Service-Lasso-Admin-Token", "")
            authorized = (bearer == "Bearer " + token and not local) or (local == token and not bearer)
            headers = {}
            if bearer: headers["Authorization"] = bearer
            if local: headers["X-Service-Lasso-Admin-Token"] = local
            conn = http.client.HTTPConnection("127.0.0.1", origin.port, timeout=2)
            try:
                conn.request("GET", self.path, headers=headers)
                response = conn.getresponse(); body = response.read(1048577)
                require(len(body) <= 1048576, "response bound")
            except (OSError, http.client.HTTPException):
                if authorized and self.path.startswith("/api/"):
                    with lock: counts["lost"] += 1
                try:
                    self.send_error(502)
                except OSError:
                    pass
                return
            finally:
                conn.close()
            # Downstream disconnect is not an upstream gateway failure.
            try:
                self.send_response(response.status)
                self.send_header("Content-Type", response.getheader("Content-Type", "application/json"))
                self.send_header("Content-Length", str(len(body)))
                self.end_headers(); self.wfile.write(body); self.wfile.flush()
                if authorized and response.status == 200 and self.path.startswith("/api/"):
                    with lock: counts["ok"] += 1
            except OSError:
                pass
        def do_POST(self):
            self.send_error(405)
    relay = ThreadingHTTPServer(("127.0.0.1", 0), Relay)
    thread = threading.Thread(target=relay.serve_forever, daemon=True); thread.start()
    terminal = None
    try:
        terminal = Session(types.SimpleNamespace(server_port=relay.server_port), (80, 24),
                           token)
        terminal.text("demo"); terminal.text("Current")
        with lock: require(counts["ok"] > 0, "initial request")
        print("READY", flush=True)
        require(sys.stdin.buffer.readline(32) == b"OBSERVE_LOSS\n", "loss command")
        with lock: before = counts["lost"]
        terminal.send(b"\x1b[15~")  # F5 explicitly refreshes this same terminal.
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            terminal.pump(.05)
            with lock: observed = counts["lost"] > before
            if observed: break
            require(not terminal.held.exited(0) and not terminal.terminal.exited(0), "terminal lifetime")
        require(observed, "loss unobserved")
        print("LOSS", flush=True)
        require(sys.stdin.buffer.readline(32) == b"OBSERVE_RESUME\n", "resume command")
        with lock: before = counts["ok"]
        terminal.send(b"\x1b[15~")
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            terminal.pump(.05)
            with lock: observed = counts["ok"] > before
            if observed: break
            require(not terminal.held.exited(0) and not terminal.terminal.exited(0), "terminal lifetime")
        require(observed, "resume unobserved")
        terminal.text("demo"); terminal.text("Current")
        terminal.close(); terminal = None
        print(json.dumps(dict(sameTerminal=True, observedLoss=True, freshReconnect=True,
                              nativeKeyboard=True, terminalRestored=True, columns=80, rows=24)), flush=True)
    finally:
        if terminal is not None:
            terminal.close()
        relay.shutdown(); thread.join(timeout=5); relay.server_close()
        require(not thread.is_alive(), "relay shutdown")


if __name__ == "__main__":
    try:
        main()
    except BaseException:
        print('{"stage":"retained-terminal","reason":"unavailable"}', file=sys.stderr)
        raise SystemExit(1)
