"""Closed projection of generated native signed-test output; no text is exported."""
import json

EVENTS = {"ready", "available", "activated", "recovered", "rolled_back"}
PANICS = {"bounded gateway event": "event-unavailable",
          "gateway did not cleanly release owned installation": "shutdown-deadline",
          "all owned installation files released and removed": "fixture-cleanup"}


def project(stdout, stderr, code):
    if not isinstance(stdout, bytes) or not isinstance(stderr, bytes) or len(stdout) > 65536 or len(stderr) > 65536:
        return dict(exit="unavailable", events=[], panic="unavailable", result="unavailable")
    events = []
    invalid = False
    for line in stderr.splitlines():
        marker = b"Windows signed update: "
        if line.startswith(marker):
            try:
                event = json.loads(line[len(marker):])["event"]
                if event not in EVENTS or len(events) >= 20:
                    raise ValueError()
                events.append(event)
            except (ValueError, TypeError, KeyError):
                invalid = True
    panic = [label for text, label in PANICS.items() if text.encode() in stderr]
    return dict(exit="zero" if code == 0 else "nonzero" if isinstance(code, int) else "unavailable",
                events=["invalid"] if invalid else events,
                panic=panic[0] if len(panic) == 1 else "multiple" if panic else "other-or-none",
                result="one-pass" if b"test result: ok. 1 passed; 0 failed" in stdout else
                       "one-failure" if b"test result: FAILED. 0 passed; 1 failed" in stdout else "other")


def succeeded(stdout, stderr, code):
    """The Rust harness writes its explicit PASS marker to stderr via eprintln!."""
    return (type(stdout) is bytes and type(stderr) is bytes and type(code) is int and code == 0
            and len(stdout) <= 65536 and len(stderr) <= 65536
            and b"test result: ok. 1 passed; 0 failed" in stdout
            and b"PASS native Windows signed notification" in stderr)
