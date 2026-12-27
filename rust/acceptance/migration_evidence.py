"""Qualification requirements for the two production-format workspace trials."""
import hashlib
import json
import suite_receipts
import platform
import sys

LIVE = "live handover and release"
VERSION = "service-lasso.migration-evidence.v1"
NAMES = ("lasso-migration-rehearsal", "lasso-gateway", "lasso-api",
         "lasso-process-custodian", "lasso-process-fixture")
SCHEMAS = ['.state/meta.json: favorite:boolean, dependencyGraphPosition:null|{x,y} bounded integers',
 'five reference lifecycle envelopes: validated read-only archive, no PID adoption']
COMMON = ['actual reference server creates and stops production lifecycle state; five actual readers',
 'reference lifecycle and metadata locks held; native lease excludes migration contenders',
 'invalid/duplicate/unknown metadata schema, future lifecycle version, foreign workspace '
 'identity and redirected metadata refused',
 'verified archive; idempotent import; stale generation refusal',
 'real process kill/reopen at all five native commit phases; accepted edits and backup '
 'retained',
 'conflicting legacy edit refused; restore before/staged/after interruption resumed '
 'idempotently']
SUPPORTED = 'actual old-owner strict reader sees native edits; stale CAS refused; current CAS accepted'
REFERENCE_METADATA = ('reference HTTP metadata patch and invalid fields compared against native API '
                      'and persisted service state')
RUNTIME_HISTORY = 'verified start-stop and start-restart-stop across native reopen read by previous lifecycle parser without owner adoption'
REFUSAL_METADATA = ('native metadata authorization, patch, stale revision, key conflict, replay '
                    'across restart and exported previous-reader copy')
REFUSAL = ('independent generated-root gateway/API/custodian start/stop with empty PATH; rollback '
 'refuses unmapped writes and retains exact accepted snapshot; no subsequent old-owner '
 'mutation')


def require(condition):
    if not condition:
        raise ValueError("invalid migration evidence")


def binaries(directory):
    result = {}
    for name in NAMES:
        digest = hashlib.sha256()
        with (directory / (name + (".exe" if sys.platform == "win32" else ""))).open("rb") as f:
            for block in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(block)
        result[name] = digest.hexdigest()
    return result


def labels(items):
    require(isinstance(items, list))
    require(all(isinstance(item, str) and item.strip() for item in items))
    require(len(items) == len(set(items)))
    return set(items)


def assess(value, code, directory):
    require(isinstance(value, dict))
    expected = binaries(directory)
    arch = {"amd64": "x64", "x86_64": "x64", "arm64": "arm64",
            "aarch64": "arm64"}[platform.machine().lower()]
    outstanding = set()
    reserved = False
    counts = {}
    for scenario, trial, extra in (("supported", value, [SUPPORTED]),
                                   ("refusal-only", value["unmappedTrial"], [REFUSAL, REFUSAL_METADATA, REFERENCE_METADATA, RUNTIME_HISTORY])):
        require(isinstance(trial, dict) and trial["scenario"] == scenario)
        require(trial["schemaVersion"] == VERSION and trial["host"] == sys.platform)
        require(trial["arch"] == arch and trial["binaries"] == expected)
        require(trial.get("ok", True) is True and trial.get("focused", False) is False)
        require(trial.get("qualified", True) is True)
        for key in ("failures", "outsideNativeProof", "unsupported", "remaining"):
            require(trial.get(key, []) == [])
        require(trial.get("requiredRemainingIssues", {}) == {})
        require(trial["supportedSchemas"] == value["supportedSchemas"])
        require(labels(trial["supportedSchemas"]).issuperset(SCHEMAS))
        checks = labels(trial["checks"])
        require(checks.issuperset(COMMON + extra))
        counts[scenario] = len(checks)
        gaps = labels(trial["remainingCases"])
        reserved |= LIVE in gaps
        outstanding.update(gaps - {LIVE})
    return {"ok": code == 0 and not outstanding, "exitCode": code,
            "passedCases": counts, "remainingCases": len(outstanding),
            "liveHandoverReserved": reserved}

def validate(raw, code, directory):
    try:
        require(len(raw) <= suite_receipts.LIMIT)
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=suite_receipts.unique,
                           parse_constant=suite_receipts.invalid)
        return assess(value, code, directory)
    except (KeyError, TypeError, ValueError, RecursionError):
        return {"ok": False, "exitCode": code, "error": "invalidMigrationReceipt"}


def execute(directory, root):
    return suite_receipts.collect_receipt(
        ["node", "rust/adoption/migration/run.mjs", directory], root,
        lambda raw, code: validate(raw, code, directory))
