"""Run pinned TUI keyboard logic inside one controller-owned Windows Job."""
import contextlib
import http.client
import http.server
import io
import json
import os
from pathlib import Path
import runpy
import sys
import types

def availability_category(raw):
    try:
        if len(raw) > 262144:
            raise ValueError("response bounds")
        data = json.loads(raw)["data"]
        caps = [v for v in data["capabilities"] if v["id"] == "service_reload"]
        bindings = [v for v in data["mutationBindings"] if v["actionId"] == "service_reload"]
        if len(caps) != 1 or len(bindings) != 1:
            raise ValueError("reload entries")
        checks = [data["availability"], caps[0]["availability"], bindings[0]["availability"]]
        if any(type(v["supported"]) is not bool or type(v["available"]) is not bool for v in checks):
            raise ValueError("availability")
        return "available" if all(v["supported"] and v["available"] for v in checks) else "unavailable"
    except (ValueError, TypeError, KeyError):
        return "invalid"


def observed_session(base, key_evidence):
    class ObservedSession(base):
        def send(self, value):
            label = key_evidence.key(value)
            try:
                return super().send(value)
            except BaseException:
                key_evidence.failed_key(label)
                raise
    return ObservedSession


def response_complete(response):
    length = getattr(response, 'length', None)
    if type(length) is int: return length == 0
    try: return response.isclosed() is True
    except (AttributeError, OSError, ValueError): return False


def recording_connection(original_connection, replay, availability=None, relay_evidence=None, key_evidence=None):
    class RecordingConnection(original_connection):
        def request(self, method, url, body=None, headers=None, **kwargs):
            self._relay_request = relay_evidence.begin(method, url, body) if relay_evidence is not None else None
            self._key_request = key_evidence.begin(method, url) if key_evidence is not None else None
            self._record = (url, body) if method == "POST" and url == "/api/operator/v2/services/demo/execute" else None
            self._availability = (availability is not None and method == "GET" and
                                  url == "/api/operator/v2/services/demo/lifecycle-availability")
            return super().request(method, url, body, headers or {}, **kwargs)
        def getresponse(self, *args, **kwargs):
            response = super().getresponse(*args, **kwargs)
            if self._record is not None or self._availability or self._relay_request is not None or self._key_request is not None:
                record = self._record
                is_availability = self._availability
                original_read = response.read
                def read(*read_args, **read_kwargs):
                    raw = original_read(*read_args, **read_kwargs)
                    if self._relay_request is not None:
                        relay_evidence.complete(self._relay_request, response.status)
                        self._relay_request = None
                    if self._key_request is not None and response_complete(response):
                        key_evidence.complete(self._key_request, response.status)
                        self._key_request = None
                    if raw and record is not None:
                        path, body = record
                        replay.append(dict(path=path, body=json.loads(body), response=json.loads(raw)))
                    if raw and is_availability and len(availability) < 16:
                        availability.append(availability_category(raw))
                    return raw
                response.read = read
            return response
    return RecordingConnection



def preview_summary(raw):
    """Project the pinned test's private failure report into fixed categories."""
    unavailable = dict(count="unavailable", statuses=[], lifecycleCount="unavailable", lifecycleStatuses=[], otherPreviewCount="unavailable",
                       otherLifecycleCount="unavailable", custodyNotice="unavailable", lifecycleNotice="unavailable",
                       menu="unavailable", current="unavailable", service="unavailable")
    try:
        if len(raw) > 1048576:
            raise ValueError("report bounds")
        report = json.loads(raw)
        calls, screen = report["calls"], report["screenTail"]
        if type(calls) is not list or len(calls) > 4096 or type(screen) is not str or len(screen) > 65536:
            raise ValueError("report fields")
        preview, lifecycle, other_preview, other_lifecycle = [], [], [], []
        for call in calls:
            if type(call) is not list or len(call) != 3:
                raise ValueError("call")
            method, path, status = call
            selected = (preview if method == "POST" and path == "/api/operator/v2/services/demo/preview" else
                        lifecycle if method == "GET" and path == "/api/operator/v2/services/demo/lifecycle-availability" else
                        other_preview if method == "POST" and type(path) is str and path.startswith("/api/operator/v2/services/") and path.endswith("/preview") else
                        other_lifecycle if method == "GET" and type(path) is str and path.startswith("/api/operator/v2/services/") and path.endswith("/lifecycle-availability") else None)
            if selected is not None:
                if type(status) is not int or not 100 <= status <= 599:
                    raise ValueError("status")
                selected.append("success" if status == 200 else "client-error" if 400 <= status < 500
                                else "server-error" if 500 <= status < 600 else "other")
        count = lambda rows: "zero" if not rows else "one" if len(rows) == 1 else "multiple"
        visible = lambda value: "visible" if value else "absent"
        return dict(count=count(preview), statuses=sorted(set(preview)), lifecycleCount=count(lifecycle),
                    lifecycleStatuses=sorted(set(lifecycle)), otherPreviewCount=count(other_preview),
                    otherLifecycleCount=count(other_lifecycle), custodyNotice=visible("Local custody unconfirmed" in screen and "Mutations blocked" in screen),
                    lifecycleNotice=visible("Core lifecycle unavailable" in screen),
                    menu=visible("Actions" in screen and "Reload" in screen),
                    current=visible("Current" in screen), service=visible("demo" in screen))
    except (ValueError, TypeError, KeyError):
        return unavailable


class KeyboardFailure(Exception):
    def __init__(self, error, preview, recovery, dimensions, availability, key_evidence):
        super().__init__(str(error))
        self.original = error
        self.preview = preview
        self.recovery = recovery
        self.dimensions = dimensions
        self.availability = availability
        self.key_evidence = key_evidence


def main():
    if len(sys.argv) != 3:
        raise ValueError("keyboard driver arguments")
    test, launcher = (Path(value).resolve(strict=True) for value in sys.argv[1:])
    sys.path.insert(0, str(test.parent))
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import windows_reload_session
    import windows_reload_key_evidence
    key_evidence = windows_reload_key_evidence.Evidence()
    module = types.ModuleType("service_mutations")
    module.Session = observed_session(windows_reload_session.Session, key_evidence)
    sys.modules["service_mutations"] = module
    sys.argv = [str(test), str(launcher)]
    captured = io.StringIO()
    admin_token = os.environ.get("RELOAD_TEST_ADMIN_TOKEN", "")
    replay, availability = [], []
    original_connection = http.client.HTTPConnection
    from windows_reload_relay_evidence import RelayEvidence, JoinedRelay
    relay_evidence = RelayEvidence()
    RecordingConnection = recording_connection(original_connection, replay, availability, relay_evidence, key_evidence)
    original_relay = http.server.ThreadingHTTPServer
    http.server.ThreadingHTTPServer = JoinedRelay
    http.client.HTTPConnection = RecordingConnection
    private_error = io.StringIO()
    recovery = os.environ.get("WIN_RELOAD_PHASE", "unavailable")
    if recovery not in ("same-terminal-post-replacement", "new-terminal-post-replacement", "before-replacement", "unavailable"):
        raise ValueError("recovery phase")
    dimensions = [int(os.environ["RELOAD_TEST_COLUMNS"]), int(os.environ["RELOAD_TEST_ROWS"])]
    try:
        try:
            with contextlib.redirect_stdout(captured), contextlib.redirect_stderr(private_error):
                namespace = runpy.run_path(str(test), run_name="__main__")
        except BaseException as error:
            observation = key_evidence.snapshot()
            windows_reload_key_evidence.validate(observation)
            raise KeyboardFailure(error, preview_summary(private_error.getvalue()), recovery, dimensions, sorted(set(availability)), observation) from None
    finally:
        http.client.HTTPConnection = original_connection
        http.server.ThreadingHTTPServer = original_relay
    evidence_path = os.environ.get("WIN_RELAY_EVIDENCE")
    if evidence_path:
        path = Path(evidence_path)
        home = Path(os.environ["WIN_RELOAD_HOME"]).resolve(strict=True)
        if not path.is_absolute() or not path.parent.resolve(strict=True).is_relative_to(home):
            raise ValueError("relay evidence unavailable")
        evidence = relay_evidence.project(recovery, dimensions, namespace.get("plans"), namespace.get("calls"), namespace.get("submissions"))
        with path.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(evidence, stream, separators=(",", ":"))
            stream.write("\n")
    replay_path = os.environ.get("WIN_REPLAY_CAPTURE")
    if replay_path:
        path = Path(replay_path)
        home = Path(os.environ["WIN_RELOAD_HOME"]).resolve(strict=True)
        if not path.is_absolute() or not path.parent.resolve(strict=True).is_relative_to(home) or len(replay) != 1:
            raise ValueError("replay capture")
        raw = json.dumps(replay[0]).encode()
        if not admin_token or admin_token.encode() in raw:
            raise ValueError("replay capture")
        descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(raw); stream.flush(); os.fsync(stream.fileno())
    result = json.loads(captured.getvalue())
    print(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except BaseException as error:
        allowed = {"launcher exited before terminal identity", "native terminal identity unavailable",
                   "terminal capture limit", "terminal credential disclosure", "terminal exited before observation",
                   "terminal observation deadline", "terminal deadline demo", "terminal deadline current",
                   "terminal deadline reload", "terminal deadline selected-demo", "terminal deadline confirmation-prompt", "terminal deadline succeeded",
                   "terminal deadline fresh-inventory", "terminal deadline confirmation-phrase", "terminal deadline predicate",
                   "terminal exit deadline", "terminal exit or restoration",
                   "ConPTY reader did not join", "process image path", "process image bytes or lifetime",
                   "not a live direct child", "changed child ancestry", "recovery handshake", "replay capture"}
        original = error.original if isinstance(error, KeyboardFailure) else error
        reason = str(original) if isinstance(original, ValueError) and str(original) in allowed else type(original).__name__
        if reason not in allowed and reason not in {"AssertionError", "OSError", "TimeoutError", "KeyError"}:
            reason = "other"
        row = dict(stage="keyboard", reason=reason)
        if isinstance(error, KeyboardFailure):
            row.update(preview=error.preview, recovery=error.recovery, dimensions=error.dimensions, availability=error.availability,
                       framing=getattr(error.original, "framing", None), keyEvidence=error.key_evidence)
        print(json.dumps(row), file=sys.stderr)
        raise SystemExit(1)
