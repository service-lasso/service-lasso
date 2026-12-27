"""Broker and prior-reader preservation. Does not authorize writable handover."""
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

import suite_receipts as receipts

CHECKS = ['real protected runtime writer/reader',
 'production Broker initialization/readiness',
 'real hashed local auth with revoked token denial',
 'typed-confirmed actual reference HTTP action',
 'one real native leaf append and replay denial',
 'actual reference recovery history',
 'real durable active claim interrupted before dispatch',
 'closed protected schemas and original byte hashes, read-only native preflight',
 'native replay binds unique claims and receipts, denies conflicts and never dispatches',
 'prior and native readers reject re-inventoried runtime and service audit mutations',
 'twelve inconsistent histories and an otherwise verified truncated operation chain refuse',
 'canonical acknowledged profile, nine changed projections and four unsettled siblings',
 'every required protected member omission refuses, including effects and both receipt/history '
 'families',
 'native OS lease contention and reopen after abrupt owner death',
 'interrupted native operator return, exclusive publication and Broker exclusion',
 'interrupted member prefix and staged publication restart, exact protected readback, revocation and ledger continuity',
 'actual reference cross-process ledger lock contention',
 'previous operator restart, once-only terminal replay, fresh dispatch and expired claim settlement',
 'changed, foreign-readable and redirected protected inputs refuse without adoption',
 'ordinary native gateway refuses unadmitted protected reference state',
 'all selected protected originals and once-only effect remain unchanged']
REMAINING = ['native protected reference workspace adoption/enrollment',
 'native local auth and revocation translation',
 'native active/completed receipt and replay translation',
 'protected restoration and interrupted restore recovery',
 'Windows protected handover execution']
MODULES = ['runtime/security/private-json.js',
 'runtime/broker/runtime.js',
 'runtime/broker/ipc-transport.js',
 'runtime/auth/local-auth-store.js',
 'runtime/operator/mcp-operations.js',
 'runtime/operator/mcp-guarded-actions.js',
 'runtime/recovery/history.js',
 'runtime/audit/store.js',
 'server/index.js']
TOOLS = ['lasso-protected-handover-rehearsal',
 'lasso-gateway',
 'lasso-api',
 'lasso-process-custodian',
 'lasso-process-fixture']
PEER = '555c23a6f0925e34351e797f414c3a58db67aaa889a4c7462de8b000dcd2bf9a'


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def assess(raw, code, tools, modules, node):
    try:
        require = receipts.require
        data = json.loads(raw.decode("utf-8"), object_pairs_hook=receipts.unique,
                          parse_constant=receipts.invalid)
        require(set(data) == {"schemaVersion", "host", "arch", "focused", "qualification", "checks",
                              "binaries", "referenceModules", "remainingGroups", "referenceNode", "preflight"})
        require(code == 0 and data["schemaVersion"] == "service-lasso.protected-handover-evidence.v1")
        require(data["host"] == "linux" and data["arch"] == "x64")
        require(data["focused"] is True and data["qualification"] is False)
        require(data["binaries"] == {**tools, "referenceBroker": PEER})
        require(data["referenceModules"] == modules and data["referenceNode"]["sha256"] == node)
        require(set(data["referenceNode"]) == {"version", "sha256"})
        require(isinstance(data["referenceNode"]["version"], str) and data["referenceNode"]["version"])
        for field, expected in (("checks", CHECKS), ("remainingGroups", REMAINING)):
            values = data[field]
            require(isinstance(values, list) and all(isinstance(entry, str) for entry in values))
            require(sorted(values) == sorted(expected))
        preflight = data["preflight"]
        require(set(preflight) == {"schemaVersion", "memberCount", "focused", "qualification",
                                   "custody", "originals", "activeClaims", "completedClaims",
                                   "irreversibleReceipts"})
        count = preflight["memberCount"]
        require(type(count) is int and 13 <= count <= 128)
        require(preflight["focused"] is True and preflight["qualification"] is False)
        require(preflight["schemaVersion"] == "service-lasso.protected-preflight.v1")
        require(preflight["custody"] == "exclusive-native-lease")
        require(preflight["originals"] == "read-only-verified")
        for key in ("activeClaims", "completedClaims", "irreversibleReceipts"):
            require(type(preflight[key]) is int and preflight[key] == 1)
        return {"ok": True, "snapshotOnly": True, "protectedHandover": False,
                "checks": len(CHECKS), "members": count, "remainingGroups": len(REMAINING)}
    except (KeyError, TypeError, ValueError, RecursionError):
        return {"ok": False, "error": "invalidProtectedSnapshotEvidence"}


def execute(root, binary):
    if sys.platform != "linux" or platform.machine().lower() not in ("x86_64", "amd64"):
        return {"ok": False, "error": "protectedSnapshotHostNotQualified"}
    tools = {name: digest(binary / name) for name in TOOLS}
    modules = {name: digest(root / "dist" / name) for name in MODULES}
    node = Path(shutil.which("node") or "").resolve(strict=True)
    node_pin = digest(node)
    with tempfile.TemporaryDirectory(prefix="handover-peer-") as directory:
        subprocess.run([sys.executable, "-B", root / "rust/broker/tests/acquire-reference.py",
                        directory], cwd=root, check=True, timeout=130, stdout=subprocess.DEVNULL)
        peer = Path(directory) / "secretsbroker"
        receipts.require(digest(peer) == PEER)
        result = receipts.collect_receipt(
            [node, root / "rust/adoption/protected/run.mjs", binary, peer, "--focused"], root,
            lambda raw, code: assess(raw, code, tools, modules, node_pin))
        if not result["ok"]:
            raise ValueError("protected snapshot evidence unavailable")
        return result
