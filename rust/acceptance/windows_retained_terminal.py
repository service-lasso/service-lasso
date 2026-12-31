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

def request_credentials(headers, token):
    """Forward the presented auth form and count only an exact sole credential."""
    bearer = headers.get("Authorization", "")
    local = headers.get("X-Service-Lasso-Admin-Token", "")
    authorized = (bearer == "Bearer " + token and not local) or (local == token and not bearer)
    forwarded = {}
    if bearer: forwarded["Authorization"] = bearer
    if local: forwarded["X-Service-Lasso-Admin-Token"] = local
    return authorized, forwarded


def require(value, reason):
    if not value:
        raise ValueError(reason)


def main():
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    sys.path.insert(0, str(Path(os.environ["WIN_RELOAD_HOME"]) / "tui-tests"))
    from windows_reload_session import Session
    import windows_retained_protocol as protocol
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
            authorized, headers = request_credentials(self.headers, token)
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
        protocol.write_marker(sys.stdout.buffer, "READY")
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
        protocol.write_marker(sys.stdout.buffer, "LOSS")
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
        protocol.write_result(sys.stdout.buffer, dict(sameTerminal=True, observedLoss=True, freshReconnect=True,
                              refreshKeySent=True, terminalRestored=True, columns=80, rows=24))
    finally:
        if terminal is not None:
            terminal.close()
        relay.shutdown(); thread.join(timeout=5); relay.server_close()
        require(not thread.is_alive(), "relay shutdown")


if __name__ == "__main__":
    try:
        main()
    except BaseException as error:
        allowed = {"origin", "token", "initial request", "loss command", "resume command", "loss unobserved",
                   "resume unobserved", "terminal lifetime", "relay shutdown", "launcher exited before terminal identity",
                   "native terminal identity unavailable", "terminal exited before observation", "terminal capture limit",
                   "terminal credential disclosure", "terminal deadline demo", "terminal deadline current", "terminal deadline predicate",
                   "terminal exit deadline", "terminal exit or restoration", "ConPTY reader did not join"}
        reason = (str(error) if isinstance(error, ValueError) and str(error) in allowed
                  else type(error).__name__ if type(error).__name__ in {"OSError", "KeyError", "AssertionError", "TimeoutError"}
                  else "other")
        print(json.dumps(dict(stage="retained-terminal", reason=reason)), file=sys.stderr)
        raise SystemExit(1)
