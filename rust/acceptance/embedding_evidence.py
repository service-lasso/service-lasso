"""Strict consumer evidence for the explicit native runtime profile."""
import json
import secrets
import subprocess

from suite_receipts import LIMIT, collect_receipt, invalid, require, unique

EXPORTS = ["assertNoSecretMaterial", "createRuntime", "scanForSecretMaterial",
           "serviceLassoSecretLeakSentinels", "startApiServer", "startRuntimeApp"]


def assess(raw, code, name, trial):
    try:
        require(len(raw) <= LIMIT and code == 0 and name in ("embedded", "packed-embedding"))
        row = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid)
        if name == "packed-embedding":
            require(isinstance(row, dict) and set(row) == {"ok", "installed", "versionMatched", "payload", "result"})
            require(row["ok"] is True and row["installed"] is True and row["versionMatched"] is True)
            size = row["payload"]
            require(isinstance(size, dict) and set(size) == {"packedBytes", "unpackedBytes", "catalogEntries"})
            require(all(type(value) is int for value in size.values()))
            require(size["catalogEntries"] == 2 and 0 < size["packedBytes"] <= 20 * 1024 ** 2
                    and 0 < size["unpackedBytes"] <= 80 * 1024 ** 2)
            row = row["result"]
        require(isinstance(row, dict) and set(row) == {"ok", "exports", "launches", "revokedAfterRestart", "trial"})
        require(row["ok"] is True and row["exports"] == EXPORTS and row["trial"] == trial)
        for key, count in (("launches", 3), ("revokedAfterRestart", 2)):
            require(type(row[key]) is int and row[key] == count)
    except (TypeError, ValueError, RecursionError):
        return {"ok": False, "error": "invalidEmbeddingReceipt"}
    return {"ok": True, "exports": 6, "launches": 3, "revokedAfterRestart": 2,
            "installed": name == "packed-embedding"}


def execute(root, binary, name):
    trial = secrets.token_hex(16)
    try:
        return collect_receipt(["node", root / "rust" / "acceptance" / (name + ".mjs"), binary, trial],
                               root, lambda raw, code: assess(raw, code, name, trial))
    except (OSError, subprocess.SubprocessError) as exc:
        return {"ok": False, "error": type(exc).__name__}
