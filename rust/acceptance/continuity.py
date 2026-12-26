"""Bounded live HTTP trials. No evidence files or externally supplied results."""
import json
import platform
import secrets
import subprocess
import sys

import suite_receipts as receipts

TRIALS = {
    "current-logs": ("acceptance/current-logs.mjs",
                     dict(reference=True, search=True, expired=True, logout=True)),
    "resume": ("acceptance/resume.mjs", dict(pages=3, abandoned=13, workerRecovered=True,
                                             logoutRevoked=True, priorRunExpired=True)),
    "broker-event-pages": ("api/tests/events.mjs",
                           dict(pages=3, restarted=True, abandoned=10, revoked=True)),
    "mcp-http-continuity": ("acceptance/http-continuity.mjs",
                            dict(stateless=True, methodPairs=12, disconnected=4, reconnected=4)),
    **{f"http-capacity-{i}": ("acceptance/http-capacity.mjs",
                             dict(held=128, resumed=1, shutdownWithPartialRequests=True))
       for i in range(1, 4)},
}


def assess(raw, code, expected):
    try:
        receipts.require(code == 0 and len(raw) <= receipts.LIMIT)
        row = json.loads(raw.decode("utf-8"), object_pairs_hook=receipts.unique,
                         parse_constant=receipts.invalid)
        receipts.require(isinstance(row, dict) and row.keys() == expected.keys())
        for key, val in expected.items():
            receipts.require(type(row[key]) is type(val) and row[key] == val)
    except (ValueError, TypeError, RecursionError):
        return {"ok": False, "error": "invalidContinuityEvidence"}
    return {"ok": True}


def run(root, binary):
    if sys.platform != "linux" or platform.machine().lower() not in ("x86_64", "amd64"):
        return {"ok": False, "error": "unsupportedHost"}
    results = {}
    for name, (path, fields) in TRIALS.items():
        challenge = secrets.token_hex(16)
        expected = dict(fields, ok=True, trial=challenge)
        try:
            results[name] = receipts.collect_receipt(
                ["node", root / "rust" / path, binary, challenge], root,
                lambda raw, code, e=expected: assess(raw, code, e))
        except (OSError, subprocess.SubprocessError) as exc:
            results[name] = {"ok": False, "error": type(exc).__name__}
    return {"ok": all(item["ok"] is True for item in results.values()), "trials": results}
