"""One controller invocation over reviewed manifests and unchanged native readers."""
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys

import migration_evidence
import store_evidence
import suite_receipts

TRIALS = ("echo-database", "echo-terminal", "openobserve-store", "localcert-store", "startup-handover")
READERS = (*migration_evidence.NAMES, "lasso-native", "examples/migration_store")
ROLES = {"echo-service": "echo-database", "echo-tui": "echo-terminal",
         "openobserve": "openobserve-store", "@localcert": "localcert-store",
         "@secretsbroker": "protected-operator", "@cli": "operator-client",
         "@tui": "operator-client", "@serviceadmin": "operator-client"}


def require(condition):
    if not condition:
        raise ValueError("unbound migration evidence")


def hash_exact(f, size):
    hasher = hashlib.sha256()
    while size:
        block = f.read(min(size, 1048576))
        require(0 < len(block) <= size)
        size -= len(block)
        hasher.update(block)
    require(f.read(1) == b"")
    return hasher.hexdigest()


def identity(path, limit, manifest=False):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and 0 < info.st_size <= limit)
    with path.open("rb") as f:
        require(os.path.samestat(info, os.fstat(f.fileno())))
        if manifest:
            raw = f.read(limit + 1)
            require(len(raw) == info.st_size)
            data = json.loads(raw.decode("utf8"), object_pairs_hook=suite_receipts.unique,
                              parse_constant=suite_receipts.invalid)
            require(type(data) is dict and data.get("id") == path.parent.name)
            digest = hashlib.sha256(raw.replace(b"\r\n", b"\n")).hexdigest()
        else:
            digest = hash_exact(f, info.st_size)
        final = path.lstat()
        require(os.path.samestat(info, final) and info.st_ctime_ns == final.st_ctime_ns
                and info.st_size == final.st_size)
    return info.st_dev, info.st_ino, info.st_ctime_ns, digest


def snapshot(root, binary):
    catalog = root / "services"
    expected = json.loads(Path(__file__).with_name("store_inventory.json").read_bytes(),
                          object_pairs_hook=suite_receipts.unique)
    require(len(expected) == 17 and ROLES.keys() <= expected.keys())
    for directory in (catalog, binary, binary / "examples"):
        require(stat.S_ISDIR(directory.lstat().st_mode))
    require({p.name for p in catalog.iterdir()} == expected.keys())
    files = {}
    for name, row in expected.items():
        folder = catalog / name
        require(stat.S_ISDIR(folder.lstat().st_mode))
        found = identity(folder / "service.json", 1048576, True)
        require(row == [ROLES.get(name, "no-declared-store"), found[-1]])
        files[name] = found
    for name in READERS:
        files[name] = identity(binary / name, 512 * 1048576)
    return files


def execute(root, binary, python=sys.executable):
    results = {}
    try:
        if sys.platform != "linux":
            # The cross-platform metadata trials remain independently executable.
            results["migration"] = migration_evidence.execute(binary, root)
            raise ValueError("Linux store trials required")
        require(set(TRIALS) == store_evidence.EXPECTED.keys())
        before = snapshot(root, binary)
        for name in ("migration", *TRIALS):
            require(name not in results and snapshot(root, binary) == before)
            if name == "migration":
                row = migration_evidence.execute(binary, root)
            else:
                interpreter = python if name == "localcert-store" else sys.executable
                row = store_evidence.execute(name, binary, root, interpreter)
            require(snapshot(root, binary) == before)
            results[name] = row
        metadata = results["migration"]
        require(type(metadata) is dict and set(metadata) == {
            "ok", "exitCode", "passedCases", "remainingCases", "liveHandoverReserved"})
        require(type(metadata["exitCode"]) is int and metadata["exitCode"] == 0)
        remaining = metadata["remainingCases"]
        require(type(remaining) is int and remaining >= 0)
        require(type(metadata["ok"]) is bool and metadata["ok"] == (remaining == 0))
        require(metadata["liveHandoverReserved"] is True)
        counts = metadata.get("passedCases")
        require(type(counts) is dict and set(counts) == {"supported", "refusal-only"})
        require(type(counts["supported"]) is int and
                counts["supported"] >= len(migration_evidence.COMMON) + 1)
        require(type(counts["refusal-only"]) is int and
                counts["refusal-only"] >= len(migration_evidence.COMMON) + 2)
        for name in TRIALS:
            row = results[name]
            require(type(row) is dict and set(row) == {"exitCode", "ok", "generatedOnly", "previousReader"})
            require(type(row["exitCode"]) is int and row["exitCode"] == 0)
            require(all(row[key] is True for key in ("ok", "generatedOnly", "previousReader")))
        results["store-binding"] = dict(ok=metadata["ok"], generatedBinding=True, manifests=17, readers=len(READERS),
                                        trials=len(TRIALS), generatedOnly=True)
    except (OSError, ValueError, KeyError, TypeError, RecursionError, subprocess.SubprocessError):
        for name in ("migration", *TRIALS, "store-binding"):
            results.setdefault(name, dict(ok=False, error="unboundStoreProof"))
    return results
