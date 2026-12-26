"""Closed generated browser journeys. Installed Admin remains a separate gate."""
import hashlib
import json
import os

import suite_receipts as receipts

COMMON = dict(ok=True, chromium=True, setup=True, password=True, token=True, logout=True,
              acknowledged=True, restart=True, drift=True, loginAudit=True, qualified=False)
CASES = [
    "capability-contract-and-public-catalog",
    *("security-alias " + role for role in ("anonymous", "admin", "observer")),
    *(f"MCP-only identity LASSO_MCP_{role}_TOKEN"
      for role in ("READ", "AUDIT", "LOG", "LIFECYCLE", "CONFIG", "RUNTIME", "UPDATE")),
    "ambiguous-identity-before-public-projection", "reference-admin-auth-wrapper",
    "public-read-grants-no-mutation", "unavailable-provisioning GET",
    "unavailable-provisioning POST", "provider-header-spoof-grants-no-identity",
    "foreign-origin-public-read-denied",
    "MCP HTTP discovery",
]
EXPECTED = {
    "browser": [
        dict(COMMON, pairedFirstRun=True, pairedSecurityTransitions=3),
        dict(COMMON, invalidPolicyDenied=True, incompleteProfileDenied=True,
             provisioned=1, warmReused=True),
        dict(suite="token-session", ok=True, qualified=False, chromium=True,
             login=True, observerDenied=True, logout=True, expiry=True, originDenied=True,
             cleanShutdown=True),
    ],
    "public-discovery": [
        dict(suite="public-discovery", ok=True, qualified=False, passed=CASES, failures=[],
             outsideNativeProof=["trusted-ingress-provider-login",
                                 "broker-first-run-provisioning-acknowledgement"]),
    ],
}


def verify(name, raw, code):
    expected = EXPECTED[name]
    receipts.require(code == 0 and len(raw) <= 16384 and raw.endswith(b"\n"))
    lines = raw[:-1].split(b"\n")
    receipts.require(len(lines) == len(expected))
    try:
        for line, wanted in zip(lines, expected):
            row = json.loads(line.decode("utf-8"), object_pairs_hook=receipts.unique,
                             parse_constant=receipts.invalid)
            receipts.require(json.dumps(row, sort_keys=True) == json.dumps(wanted, sort_keys=True))
    except (ValueError, RecursionError):
        raise ValueError("invalid browser evidence") from None
    return len(lines)


def participants(name, binary):
    names = ["lasso-gateway", "lasso-api", "lasso-process-custodian"]
    if name == "browser":
        names.extend(["lasso-process-fixture", "examples/broker-fixture"])
    return [binary / (n + (".exe" if os.name == "nt" else "")) for n in names]


def hashes(paths):
    result = {}
    for path in paths:
        receipts.require(not path.is_symlink() and path.is_file() and path.stat().st_size > 0)
        with path.open("rb") as stream:
            result[path.name] = hashlib.file_digest(stream, "sha256").hexdigest()
    return result


def run(name, root, binary, *cache_args):
    paths = participants(name, binary)
    before = hashes(paths)
    argv = (["node", "rust/api/tests/browser/run.mjs", binary, "--combined", *cache_args]
            if name == "browser" else ["node", "rust/acceptance/discovery.mjs", binary])
    count = receipts.collect_receipt(argv, root, lambda raw, code: verify(name, raw, code))
    receipts.require(type(count) is int and count == len(EXPECTED[name]) and hashes(paths) == before)
    return {"journeys": count, "hashes": before, "qualified": False}
