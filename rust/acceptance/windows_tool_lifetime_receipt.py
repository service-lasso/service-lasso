"""Closed generated native tool-lifetime receipt; never a product qualification."""
import json
import os
from pathlib import Path
import re

import windows_member_schema

FIELDS = {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt", "rustcImage",
          "rootExit", "compiledImage", "compileSampling", "classesDuringCompile", "initialMembers", "naturalJobExit", "elapsedMs", "cleanup", "heldMembersAfterCleanup",
          "linkImage", "vctipImage", "sameToolDirectory", "matchOriginalBuild", "loadedSectionIdentity",
          "cDependencyExercised", "fixtureDisposition", "failure"}


def validate(row):
    if type(row) is not dict or set(row) != FIELDS or row["qualified"] is not False:
        raise ValueError("lifetime receipt fields")
    if type(row["host"]) is not str or row["host"] not in {"win32-x64", "win32-arm64"} or row["scope"] != row["host"] + "-generated-rustc-lifetime":
        raise ValueError("lifetime receipt host")
    if type(row["testSourceRevision"]) is not str or not re.fullmatch(r"[0-9a-f]{40}", row["testSourceRevision"]):
        raise ValueError("lifetime receipt source")
    if any(type(row[key]) is not str or not re.fullmatch(r"[1-9][0-9]*", row[key]) for key in ("runId", "runAttempt")):
        raise ValueError("lifetime receipt run")
    if type(row["rustcImage"]) is not str or not re.fullmatch(r"[0-9a-f]{64}", row["rustcImage"]):
        raise ValueError("lifetime receipt compiler")
    if type(row["compiledImage"]) is not str or not (row["compiledImage"] == "unavailable" or re.fullmatch(r"[0-9a-f]{64}", row["compiledImage"])):
        raise ValueError("lifetime receipt image")
    if row["linkImage"] != "unavailable" or row["vctipImage"] != "unavailable":
        raise ValueError("lifetime receipt image")
    if type(row["rootExit"]) is not str or row["rootExit"] not in {"zero", "nonzero", "unavailable"} or type(row["naturalJobExit"]) is not bool:
        raise ValueError("lifetime receipt exit")
    if row["rootExit"] != "zero" and row["compiledImage"] != "unavailable":
        raise ValueError("lifetime receipt compiled image")
    if row["elapsedMs"] != "unavailable" and (type(row["elapsedMs"]) is not int or not 0 <= row["elapsedMs"] <= 86400000):
        raise ValueError("lifetime receipt duration")
    if row["naturalJobExit"] and type(row["elapsedMs"]) is not int:
        raise ValueError("lifetime receipt duration")
    if type(row["failure"]) is not str or row["failure"] not in {"none", "compile-failed", "root-timeout", "natural-timeout", "observation", "cleanup", "other"}:
        raise ValueError("lifetime receipt failure")
    if type(row["cleanup"]) is not str or row["cleanup"] not in {"natural-empty", "abort-verified", "unknown"}:
        raise ValueError("lifetime receipt cleanup")
    if row["naturalJobExit"] != (row["cleanup"] == "natural-empty"):
        raise ValueError("lifetime receipt natural exit")
    if row["naturalJobExit"] and row["rootExit"] == "unavailable":
        raise ValueError("lifetime receipt natural exit")
    if row["failure"] == "none" and (row["rootExit"] != "zero" or not row["naturalJobExit"] or row["compiledImage"] == "unavailable"):
        raise ValueError("lifetime receipt completion")
    if row["compileSampling"] != "best-effort":
        raise ValueError("lifetime receipt sampling")
    classes = row["classesDuringCompile"]
    if type(classes) is not list or any(type(v) is not str or v not in windows_member_schema.CLASSES for v in classes) or classes != sorted(set(classes)):
        raise ValueError("lifetime receipt classes")
    windows_member_schema.validate(row["initialMembers"], row["heldMembersAfterCleanup"])
    if row["cleanup"] in {"natural-empty", "abort-verified"} and row["initialMembers"]["state"] != "not-attempted" and row["heldMembersAfterCleanup"] not in {"observed-exited", "none-observed"}:
        raise ValueError("lifetime receipt held exit")
    if row["cleanup"] == "unknown" and row["heldMembersAfterCleanup"] not in {"unknown", "not-attempted"}:
        raise ValueError("lifetime receipt held exit")
    if row["sameToolDirectory"] != "unavailable" or row["matchOriginalBuild"] != "unavailable":
        raise ValueError("lifetime receipt comparison")
    if row["loadedSectionIdentity"] is not False or row["cDependencyExercised"] is not False:
        raise ValueError("lifetime receipt limits")
    if row["cleanup"] == "unknown" and row["fixtureDisposition"] == "removed":
        raise ValueError("lifetime receipt fixture")
    if type(row["fixtureDisposition"]) is not str or row["fixtureDisposition"] not in {"removed", "ephemeral-not-exported"}:
        raise ValueError("lifetime receipt fixture")
    return row


def write(path, row):
    validate(row)
    path = Path(path)
    temporary = path.with_suffix(".tmp")
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    if path.exists():
        raise ValueError("lifetime receipt exists")
    os.replace(temporary, path)
    if validate(json.loads(path.read_bytes())) != row:
        raise ValueError("lifetime receipt drift")
