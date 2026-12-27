"""Bounded qualification diagnostics, never raw generated child output."""
import queue
import threading

PREFIX = b"[service-lasso] native launch unconfirmed at "
PHASES = {PREFIX + name.encode("ascii"): name for name in (
    "credential", "owner-selection", "active-services", "components",
    "owner-launch", "ready-selection", "ready-services", "command-custody",
    "gateway-spawn", "component-identity", "prior-retirement", "other",
)}


def classify(data):
    if len(data) > 4096 or not data.endswith(b"\n"):
        return "unknown"
    matches = [line.removesuffix(b"\r") for line in data[:-1].split(b"\n")
               if line.startswith(PREFIX)]
    return PHASES.get(matches[0], "unknown") if len(matches) == 1 else "unknown"


def phase(stream):
    result = queue.Queue(maxsize=1)

    def read():
        try:
            result.put(classify(stream.read(4097)))
        except (OSError, ValueError):
            result.put("unknown")

    threading.Thread(target=read, daemon=True).start()
    try:
        return result.get(timeout=2)
    except queue.Empty:
        return "unknown"
