"""Closed early-failure projection for the generated native comparison."""
import json
import os
from pathlib import Path
import re

from windows_linker_provenance import ProvenanceFailure
from windows_owned_build import DISPOSITIONS

PHASES = {"input", "source", "host", "compiler-selection", "tool-provenance", "baseline", "baseline-receipt",
          "baseline-custody", "alternative", "alternative-receipt", "comparison", "comparison-receipt", "gate", "cleanup"}
TOOL_STAGES = {"compiler-chain", "compiler-version", "sysroot", "linker-chain", "linker-version", "post-recheck", "cleanup"}
DETAILS = {"not-applicable", "path", "directory", "file", "image-read", "empty-image", "over-limit", "native-image"}
KINDS = {"build-failure", "os-error", "value-error", "other"}


def cause(phase, error):
    if type(phase) is not str or phase not in PHASES: raise ValueError("linker diagnostic phase")
    stage, disposition, detail = "not-applicable", "not-applicable", "not-applicable"
    if isinstance(error, ProvenanceFailure):
        stage, kind, disposition, detail = error.stage, error.kind, error.disposition, error.detail
    else:
        kind = "os-error" if isinstance(error, OSError) else "value-error" if isinstance(error, ValueError) else "other"
    row = dict(phase=phase, reason=kind, toolStage=stage, disposition=disposition, toolDetail=detail)
    validate_cause(row)
    return row


def validate_cause(row):
    if type(row) is not dict or set(row) != {"phase", "reason", "toolStage", "disposition", "toolDetail"}:
        raise ValueError("linker diagnostic cause")
    allowed = (("phase", PHASES), ("reason", KINDS), ("toolStage", TOOL_STAGES | {"not-applicable"}),
               ("disposition", DISPOSITIONS | {"not-applicable"}), ("toolDetail", DETAILS))
    if any(type(row[key]) is not str or row[key] not in values for key, values in allowed):
        raise ValueError("linker diagnostic cause")
    if row["toolDetail"] != "not-applicable" and (row["phase"] != "tool-provenance" or row["toolStage"] != "linker-chain"):
        raise ValueError("linker diagnostic detail")


def project(host, source, run_id, attempt, causes, fixture):
    if type(host) is not str or host not in {"win32-x64", "win32-arm64"} or type(source) is not str or not re.fullmatch(r"[0-9a-f]{40}", source):
        raise ValueError("linker diagnostic binding")
    if any(type(v) is not str or not re.fullmatch(r"[1-9][0-9]*", v) for v in (run_id, attempt)):
        raise ValueError("linker diagnostic binding")
    if type(causes) is not list or not 1 <= len(causes) <= 2:
        raise ValueError("linker diagnostic causes")
    for entry in causes: validate_cause(entry)
    if type(fixture) is not str or fixture not in {"not-created", "removed", "ephemeral-not-exported"}:
        raise ValueError("linker diagnostic fixture")
    return dict(qualified=False, scope=host + "-linker-comparison-diagnostic", host=host, testSourceRevision=source,
                runId=run_id, runAttempt=attempt, causes=causes, fixtureDisposition=fixture)


def write(path, row):
    expected = project(row["host"], row["testSourceRevision"], row["runId"], row["runAttempt"], row["causes"], row["fixtureDisposition"])
    if row != expected: raise ValueError("linker diagnostic fields")
    path = Path(path); temporary = path.with_suffix(".tmp")
    if path.exists(): raise ValueError("linker diagnostic exists")
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    os.replace(temporary, path)
    if json.loads(path.read_bytes()) != row: raise ValueError("linker diagnostic drift")
