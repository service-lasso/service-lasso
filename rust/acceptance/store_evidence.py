"""Check generated store receipts without promoting them to live migration proof."""
import json
import re
import sys
import platform

DECLARATIONS = {
    "@localcert": ["CAROOT", "HOME", "SERVICE_DATA_FILE_PFX", "SERVICE_DATA_FILE_KEY", "SERVICE_DATA_FILE_CERT"],
    "echo-service": ["ECHO_STATE_PATH", "ECHO_DB_PATH"],
    "echo-tui": ["ECHO_STATE_PATH", "ECHO_DB_PATH"],
    "openobserve": ["ZO_DATA_DIR"],
}
READBACK = dict(ok=True, qualified=False, previousOwnerReadback=True)
EXPECTED = {
    "echo-database": dict(READBACK, schema="echo.events", retiredSnapshots=2,
                          snapshotRefusals=4, refusals=7, declarations=DECLARATIONS,
                          supported=["echo-service/ECHO_DB_PATH"]),
    "terminal-migration": dict(READBACK, service="echo-tui", imported=3, returned=4,
                               previousOwnerRows=7, refusals=4),
    "openobserve-store": dict(READBACK, schema="openobserve.local.disk",
                              imported=1, returned=2, refusals=8),
    "localcert-store": dict(READBACK, schema="localcert", files=5, preservedCA=True,
                            nativeRefusals=4, readerRefusals=5),
    "startup-return": dict(ok=True, enabledLaunch=True, disabledReopen=True,
                           interruptedExport=True, previousReader=True),
}


def require(condition):
    if not condition:
        raise ValueError("invalid store evidence")


def assess(name, value, code):
    require(sys.platform == "linux" and platform.machine().lower() in {"x86_64", "amd64"})
    require(code == 0 and type(value) is dict and name in EXPECTED)
    row = value.copy()
    if name == "echo-database":
        digests = []
        for key, field, count in [("imported", "imported", 4), ("returned", "restored", 7)]:
            entry = row.pop(key)
            require(type(entry) is dict and set(entry) == {field, "digest"})
            require(type(entry[field]) is int and entry[field] == count)
            digest = entry["digest"]
            require(isinstance(digest, str) and re.fullmatch("[0-9a-f]{64}", digest))
            digests.append(digest)
        require(digests[0] != digests[1])
    # JSON equality preserves distinctions that Python equality loses (true, 1, 1.0).
    require(json.dumps(row, sort_keys=True, allow_nan=False) ==
            json.dumps(EXPECTED[name], sort_keys=True))
    return {"ok": True, "exitCode": 0, "previousReader": True, "generatedOnly": True}
