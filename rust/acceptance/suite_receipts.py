"""Validate process-local suite results without publishing raw subprocess data."""
import hashlib
import json
import platform
import sys
import re
import subprocess
import threading

LIMIT = 256 * 1024
REQUIRED = {
    "http": {"reference-native /api/dashboard", "native-auth-required",
             "native-observer-read", "native-observer-mutation-denied"},
    "operations": {"sealed_audit_is_required_before_dispatch_and_reopen",
                   "full_workspace_refuses_operation_and_keeps_service",
                   "native_gateway_ownership_authorization_and_replay",
                   "retirement_rejects_ambiguous_effects_and_corrupt_committed_history",
                   "owner-loss", "cancel-check", "cancel-download", "install-replay"},
    "scheduled-api": {"dagu-one-shot-replay", "dagu-reference-admission",
                      "real-operator-effect-replay", "declared-schedule-effect-deduplication",
                      "gateway-restart-persists-family-and-occurrence",
                      "real-utc-recurrence-after-restart", "durable-cancellation-denials",
                      "dispatch-definition-revocation", "private-ledger-and-owned-teardown"},
    "calendar-api": {
        'authentication-confirmation-capability-denials',
        'real-operator-effect-replay',
        'policy-api-restart-preserves-service-identity',
        'real-quarter-hour-offset-calendar-slot',
        'six-field-second-recurrence-and-restart',
        'declared-schedule-effect-deduplication',
        'gateway-restart-persists-family-and-occurrence',
        'real-iana-calendar-recurrence-after-restart',
        'durable-cancellation-denials',
        'real-definite-failure-disable-family-reopen',
        'definite-opted-retry-deadline-survives-reopen-and-overlap-skips',
        'dispatch-definition-revocation',
        'credential-rotation-denies-old-calendar-and-admits-new-owner',
        'private-ledger-and-owned-teardown',
    },
    "providers": {"not-ready", "unknown-provider", "consumer-argv", "environment-override",
                  "no-provider-daemon", "owned-stop", "no-path"},
}
GAPS = {"operations": "remaining", "http": "outsideNativeProof", "scheduled-api": "unsupported",
        "calendar-api": "unsupported",
        "providers": "requiredRemainingIssues", "clients": "remaining"}


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate result key")
    return obj


def invalid(_):
    raise ValueError("invalid JSON number")


def require(condition):
    if not condition:
        raise ValueError("invalid trial evidence")


def client_proof(value):
    def digest(text):
        return isinstance(text, str) and re.fullmatch("[0-9a-f]{64}", text)
    require(value["reconnected"] is True and value["cliReads"] == 6)
    for name in ("@cli", "@tui"):
        row = value["operators"][name]
        require(row["offline"] is True and digest(row["binarySha256"]) and digest(row["sha256"]))
    cold, warm = value["echo"]["cold"], value["echo"]["warm"]
    require(cold["reused"] is False and warm["reused"] is True)
    require(digest(cold["sha256"]) and cold["sha256"] == warm["sha256"])


def verify_channel(value):
    bins = value["echo"]["binaries"]
    pins = {key: value["operators"][key]["binarySha256"] for key in ("@cli", "@tui")}
    verify_channel_identities(value["channel"], bins, pins)


def verify_channel_identities(channel, bins, pins):
    stages = ("baseline", "trial-refused", "activated", "recovered", "recovered-again", "rolled-back")
    require(isinstance(channel, dict) and set(channel) == {
        "cliReads", "retainedPane", "closed", "identities", "stages", "host"})
    require(channel["closed"] is True and channel["retainedPane"] is True
            and type(channel["cliReads"]) is int and channel["cliReads"] == len(stages))
    require(sys.platform == "linux" and type(channel["host"]) is str
            and channel["host"] in {"linux-x86_64", "linux-aarch64"}
            and channel["host"] == "linux-" + platform.machine())
    require(isinstance(bins, dict) and set(bins) == {"lasso-gateway", "lasso-api", "lasso-process-custodian"})
    require(all(isinstance(v, str) and re.fullmatch("[0-9a-f]{64}", v) for v in bins.values()))
    require(isinstance(pins, dict) and set(pins) == {"@cli", "@tui"}
            and all(isinstance(v, str) and re.fullmatch("[0-9a-f]{64}", v) for v in pins.values())
            and len(set(pins.values())) == 2 and channel["identities"] == {**bins, **pins})
    rows = channel["stages"]
    require(isinstance(rows, list) and len(rows) == len(stages))
    last = 0
    for row, stage in zip(rows, stages):
        require(isinstance(row, list) and len(row) == 2 and row[0] == stage
                and type(row[1]) is int and row[1] > last)
        last = row[1]


def assess(name, raw, code, reference):
    result = {"ok": False, "exitCode": code}
    if len(raw) > LIMIT:
        return dict(result, error="oversizedReceipt")
    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid)
        require(isinstance(value, dict) and value["suite"] == name)
        require(isinstance(value["ok"], bool))
        blocked = {}
        for key in ("outsideNativeProof", "unsupported", "requiredRemainingIssues",
                    "remaining", "failures", "remainingCases"):
            if key in value or GAPS.get(name) == key:
                entries = value[key]
                require(isinstance(entries, dict if key == "requiredRemainingIssues" else list))
                if entries:
                    blocked[key] = len(entries)
        if name == "clients":
            client_proof(value)
            if value.get("focused", False) is False:
                verify_channel(value)
            result.update(cliReads=6, reconnected=True)
        else:
            cases = value["cases" if name == "providers" else "passed"]
            require(isinstance(cases, list) and all(isinstance(s, str) and s.strip() for s in cases))
            require(len(set(cases)) == len(cases))
            result["passedCases"] = len(cases)
            missing = REQUIRED[name].difference(cases)
            if missing:
                blocked["missingCases"] = len(missing)
        if name == "http":
            require(value["referenceDigest"] == hashlib.sha256(reference).hexdigest())
            require(isinstance(value["failures"], list) and isinstance(value["qualified"], bool))
        if name == "providers":
            require(isinstance(value["runtimes"], list))
            require(sorted(value["runtimes"]) == ["@java", "@node", "@python"])
        if value.get("focused", False) is not False:
            blocked["focused"] = True
        if value.get("qualified", True) is not True:
            blocked["unqualified"] = True
        if blocked:
            result["blockers"] = blocked
        result["ok"] = code == 0 and value["ok"] and not blocked
        if not result["ok"] and not blocked:
            result["error"] = "suiteFailed"
    except (ValueError, KeyError, TypeError, RecursionError):
        result["error"] = "invalidReceipt"
    return result


def collect_receipt(argv, root, evaluate):
    # Drain concurrently so even a driver that never closes stdout has a deadline.
    # The reader owns the pipe. Keep at most LIMIT + 1 bytes, including on Windows.
    done = threading.Event()
    raw = bytearray()
    process = subprocess.Popen(argv, cwd=root,
                               stdout=subprocess.PIPE, bufsize=0)
    failed = threading.Event()

    def collect():
        try:
            with process.stdout as stream:
                while len(raw) <= LIMIT:
                    chunk = stream.read(min(65536, LIMIT + 1 - len(raw)))
                    if not chunk:
                        break
                    raw.extend(chunk)
        except OSError:
            failed.set()
        finally:
            done.set()

    try:
        threading.Thread(target=collect, daemon=True).start()
        if not done.wait(900):
            raise subprocess.TimeoutExpired(process.args, 900)
        if len(raw) > LIMIT or failed.is_set():
            process.kill()
        code = process.wait(timeout=10)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
    if failed.is_set():
        return {"ok": False, "exitCode": code, "error": "receiptReadFailed"}
    if len(raw) > LIMIT:
        return {"ok": False, "exitCode": code, "error": "oversizedReceipt"}
    return evaluate(bytes(raw), code)


def execute(name, driver, binary, root):
    return collect_receipt(["node", driver, binary], root, lambda raw, code: assess(
        name, raw, code, (driver.parent / "reference.json").read_bytes()))
