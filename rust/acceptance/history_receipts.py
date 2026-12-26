"""Require independent compatible and audited roots and exact reference receipts."""
import json
import subprocess

CASES = {
    "config-scalar": {"cases": 232, "accepted": 58},
    "history-diff": {"referenceCases": 66, "wholeSubtree": True},
}
READERS = ("history-audited", "history-compatible")


def _unique(pairs):
    if len(dict(pairs)) != len(pairs):
        raise ValueError("duplicate field")
    return dict(pairs)


def execute(name, here, binary, root, prior=None):
    try:
        if name in READERS:
            compatible = name == "history-compatible"
            if not prior or prior.resolve() == binary.resolve():
                raise ValueError("independent prior required")
            expected = dict(history=True, restore=True, previousReader=compatible,
                            peerDenied=not compatible, auditRefusedUnchanged=not compatible,
                            backups=4, replay=True, diff=True, drift=True, stale=True, restart=True)
            command = ["node", here / "history-http.mjs", binary, prior]
            if compatible:
                command.append("--compatible")
        else:
            expected = CASES[name].copy()
            command = ["node", here / (name + ".mjs"), binary]
        expected.update(ok=True, qualified=False)
        trial = subprocess.run(command, cwd=root, capture_output=True, timeout=120, check=True)
        if len(trial.stdout) > 4096:
            raise ValueError("oversized receipt")
        result = json.loads(trial.stdout, object_pairs_hook=_unique)
        if result != expected or any(type(result[k]) is not type(v) for k, v in expected.items()):
            raise ValueError("unexpected receipt")
        return expected
    except (OSError, ValueError, subprocess.SubprocessError, RecursionError) as exc:
        return {"ok": False, "error": type(exc).__name__}
