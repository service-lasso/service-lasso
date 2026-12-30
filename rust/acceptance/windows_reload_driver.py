"""Run pinned TUI keyboard logic inside one controller-owned Windows Job."""
import contextlib
import http.client
import io
import json
import os
from pathlib import Path
import runpy
import sys
import types

def recording_connection(original_connection, replay):
    class RecordingConnection(original_connection):
        def request(self, method, url, body=None, headers=None, **kwargs):
            self._record = (url, body) if method == "POST" and url == "/api/operator/v2/services/demo/execute" else None
            return super().request(method, url, body, headers or {}, **kwargs)
        def getresponse(self, *args, **kwargs):
            response = super().getresponse(*args, **kwargs)
            if self._record is not None:
                path, body = self._record
                original_read = response.read
                def read(*read_args, **read_kwargs):
                    raw = original_read(*read_args, **read_kwargs)
                    if raw:
                        replay.append(dict(path=path, body=json.loads(body), response=json.loads(raw)))
                    return raw
                response.read = read
            return response
    return RecordingConnection



def main():
    if len(sys.argv) != 3:
        raise ValueError("keyboard driver arguments")
    test, launcher = (Path(value).resolve(strict=True) for value in sys.argv[1:])
    sys.path.insert(0, str(test.parent))
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import windows_reload_session
    module = types.ModuleType("service_mutations")
    module.Session = windows_reload_session.Session
    sys.modules["service_mutations"] = module
    sys.argv = [str(test), str(launcher)]
    captured = io.StringIO()
    admin_token = os.environ.get("RELOAD_TEST_ADMIN_TOKEN", "")
    replay = []
    original_connection = http.client.HTTPConnection
    RecordingConnection = recording_connection(original_connection, replay)
    http.client.HTTPConnection = RecordingConnection
    try:
        with contextlib.redirect_stdout(captured), contextlib.redirect_stderr(io.StringIO()):
            runpy.run_path(str(test), run_name="__main__")
    finally:
        http.client.HTTPConnection = original_connection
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
                   "terminal deadline reload", "terminal deadline confirmation-prompt", "terminal deadline succeeded",
                   "terminal deadline fresh-inventory", "terminal deadline confirmation-phrase", "terminal deadline predicate",
                   "terminal exit deadline", "terminal exit or restoration",
                   "ConPTY reader did not join", "process image path", "process image bytes or lifetime",
                   "not a live direct child", "changed child ancestry", "recovery handshake", "replay capture"}
        reason = str(error) if isinstance(error, ValueError) and str(error) in allowed else type(error).__name__
        if reason not in allowed and reason not in {"AssertionError", "OSError", "TimeoutError", "KeyError"}:
            reason = "other"
        print(json.dumps(dict(stage="keyboard", reason=reason)), file=sys.stderr)
        raise SystemExit(1)
