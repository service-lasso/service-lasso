"""Run pinned TUI keyboard logic inside one controller-owned Windows Job."""
import contextlib
import io
import json
import os
from pathlib import Path
import runpy
import sys
import types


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
    with contextlib.redirect_stdout(captured), contextlib.redirect_stderr(io.StringIO()):
        runpy.run_path(str(test), run_name="__main__")
    result = json.loads(captured.getvalue())
    print(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except BaseException as error:
        allowed = {"launcher exited before terminal identity", "native terminal identity unavailable",
                   "terminal capture limit", "terminal credential disclosure", "terminal exited before observation",
                   "terminal observation deadline", "terminal exit deadline", "terminal exit or restoration",
                   "ConPTY reader did not join", "process image path", "process image bytes or lifetime",
                   "not a live direct child", "changed child ancestry", "recovery handshake"}
        reason = str(error) if isinstance(error, ValueError) and str(error) in allowed else type(error).__name__
        if reason not in allowed and reason not in {"AssertionError", "OSError", "TimeoutError", "KeyError"}:
            reason = "other"
        print(json.dumps(dict(stage="keyboard", reason=reason)), file=sys.stderr)
        raise SystemExit(1)
