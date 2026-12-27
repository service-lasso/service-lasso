"""Validate #2317 receipts after bounded collection and strict JSON decoding."""
import json
import re
import runpy

import suite_receipts

ROUTES = frozenset((
    "/api/setup/status", "/api/runtime/security", "/api/runtime/auth/local",
    "/api/dashboard", "/api/dashboard/services", "/api/operator/inbox/counts",
    "/api/runtime/instance", "/api/network", "/api/metrics",
    "/api/services/%40secretsbroker/operations/telemetry",
))
PAIR = {"complete", "launches", "restartRevoked", "logoutRevoked"}
TOP = PAIR | {"catalog", "html", "ok", "populated", "proxy", "qualified", "staged", "suite"}
LAUNCH = {"dashboard", "endpoints", "gaps", "invalidLoginDenied", "observerDenied"}


def require(condition):
    if not condition:
        raise ValueError("invalid installed browser receipt")


def pair(data):
    for key in ("complete", "restartRevoked", "logoutRevoked"):
        require(data[key] is True)
    launches = data["launches"]
    require(isinstance(launches, list) and len(launches) == 2)
    for launch in launches:
        require(isinstance(launch, dict) and launch.keys() == LAUNCH)
        for key in ("dashboard", "invalidLoginDenied", "observerDenied"):
            require(launch[key] is True)
        require(launch["gaps"] == [])
        endpoints = launch["endpoints"]
        require(isinstance(endpoints, list) and len(endpoints) == len(ROUTES))
        seen = set()
        for item in endpoints:
            require(isinstance(item, dict) and item.keys() == {"path", "status"})
            require(type(item["status"]) is int and item["status"] == 200)
            seen.add(item["path"])
        require(seen == ROUTES)


def assess(value, code, pin):
    """Use only the controller's trusted catalog pin, never a child-selected pin."""
    failure = {"ok": False, "exitCode": code, "error": "invalidInstalledAdminEvidence"}
    try:
        require(code == 0 and isinstance(value, dict) and value.keys() == TOP)
        require(value["suite"] == "admin" and value["staged"] is False)
        require(value["ok"] is True and value["qualified"] is True)
        for name in ("proxy", "html"):
            require(re.fullmatch("[0-9a-f]{64}", value[name]))
        require(value["catalog"] == dict(zip(("repo", "tag", "asset", "sha256"), pin, strict=True)))
        pair(value)
        populated = value["populated"]
        require(isinstance(populated, dict) and populated.keys() == PAIR)
        pair(populated)
    except (KeyError, TypeError, ValueError):
        return failure
    return {"ok": True, "exitCode": 0, "launches": 4, "endpointChecks": 4 * len(ROUTES)}


def decode(raw, code, pin):
    try:
        require(len(raw) <= suite_receipts.LIMIT)
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=suite_receipts.unique,
                           parse_constant=suite_receipts.invalid)
    except (ValueError, RecursionError):
        value = None
    return assess(value, code, pin)


def execute(driver, binary, root):
    pin = runpy.run_path(str(driver.with_name("admin-catalog.py")))["PIN"]
    return suite_receipts.collect_receipt(
        ["node", driver, binary], root, lambda raw, code: decode(raw, code, pin))
