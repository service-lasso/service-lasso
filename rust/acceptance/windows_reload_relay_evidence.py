"""Closed per-phase projection of completed pinned relay requests."""
import http.server
import json
import threading
import time


class JoinedRelay(http.server.ThreadingHTTPServer):
    """Bounded drain of every accepted handler, including daemon handlers."""
    def __init__(self, *args, **kwargs):
        self._drain = threading.Condition()
        self._accepted = 0
        self._handlers = []
        super().__init__(*args, **kwargs)

    def process_request(self, request, client_address):
        with self._drain: self._accepted += 1
        try: super().process_request(request, client_address)
        except BaseException:
            with self._drain:
                self._accepted -= 1
                self._drain.notify_all()
            raise

    def process_request_thread(self, request, client_address):
        with self._drain: self._handlers.append(threading.current_thread())
        try: super().process_request_thread(request, client_address)
        finally:
            with self._drain:
                self._accepted -= 1
                self._drain.notify_all()

    def server_close(self):
        super().server_close()
        deadline = time.monotonic() + 15
        with self._drain:
            if not self._drain.wait_for(lambda: self._accepted == 0, timeout=15):
                raise ValueError("relay handler drain unavailable")
            handlers = list(self._handlers)
        for handler in handlers:
            handler.join(max(0, deadline - time.monotonic()))
            if handler.is_alive(): raise ValueError("relay handler drain unavailable")


def kind(method, path):
    if method == "POST" and type(path) is str and path.startswith("/api/operator/v2/services/"):
        if path.endswith("/preview"): return "preview" if path == "/api/operator/v2/services/demo/preview" else "other"
        if path.endswith("/execute"): return "execute" if path == "/api/operator/v2/services/demo/execute" else "other"
    return None


class RelayEvidence:
    def __init__(self):
        self.lock = threading.Lock()
        self.pending = 0
        self.calls = []

    def begin(self, method, path, body):
        selected = kind(method, path)
        action = None
        if selected == "preview":
            try: action = json.loads(body).get("actionId")
            except (ValueError, TypeError, AttributeError): action = None
        with self.lock: self.pending += 1
        return selected, action

    def complete(self, request, status):
        with self.lock:
            self.pending -= 1
            if request[0] is not None: self.calls.append((*request, status))

    def project(self, phase, dimensions, plans, pinned_calls, submissions):
        phases = {"before-replacement": [80, 24], "same-terminal-post-replacement": [80, 24],
                  "new-terminal-post-replacement": [120, 36]}
        if phase not in phases or dimensions != phases[phase]: raise ValueError("relay evidence binding")
        with self.lock: calls, pending = list(self.calls), self.pending
        try:
            observed = [(kind(method, path), status) for method, path, status in pinned_calls if kind(method, path) is not None]
            valid = (pending == 0 and calls == [("preview", "service_reload", 200), ("execute", None, 200)]
                     and observed == [("preview", 200), ("execute", 200)]
                     and type(plans) is list and len(plans) == 1 and type(plans[0]) is dict and plans[0].get("targets") == ["demo"]
                     and type(submissions) is list and len(submissions) == 1
                     and submissions[0]["operation"]["actionId"] == "service_reload")
        except (TypeError, ValueError, KeyError): valid = False
        if not valid: raise ValueError("relay evidence unavailable")
        return dict(phase=phase, dimensions=dimensions, demoPreview=1, reloadAction=1,
                    demoTarget=1, demoExecute=1, otherTarget=0)
