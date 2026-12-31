"""Closed individual generated linker case, including conservative exit bound."""
import json
import hashlib
import os
from pathlib import Path
import re

import windows_tool_lifetime_receipt
from windows_linker_comparison_receipt import within_30

SOURCE_SHA = hashlib.sha256(b"fn main() {}\n").hexdigest()

FIELDS = {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt", "profile", "rustcImage",
          "rustLldImage", "sourceImage", "result", "exitUpperMs", "within30Seconds", "gateTiming",
          "linkerObserved", "linkerExited", "loadedSectionIdentity", "cDependencyExercised", "abiQualified"}


def make(host, source, run_id, attempt, profile, rustc_sha, linker_sha, source_sha, result, upper, witness):
    row = dict(qualified=False, scope=host + "-generated-linker-case", host=host, testSourceRevision=source,
               runId=run_id, runAttempt=attempt, profile=profile, rustcImage=rustc_sha, rustLldImage=linker_sha,
               sourceImage=source_sha, result=result, exitUpperMs=upper, within30Seconds=within_30(result, upper),
               gateTiming="last-live-to-job-empty-upper-bound", linkerObserved=witness, linkerExited=witness,
               loadedSectionIdentity=False, cDependencyExercised=False, abiQualified=False)
    return validate(row)


def validate(row):
    if type(row) is not dict or set(row) != FIELDS or row["qualified"] is not False:
        raise ValueError("linker case fields")
    if type(row["host"]) is not str or row["host"] not in {"win32-x64", "win32-arm64"} or row["scope"] != row["host"] + "-generated-linker-case":
        raise ValueError("linker case host")
    if type(row["testSourceRevision"]) is not str or not re.fullmatch(r"[0-9a-f]{40}", row["testSourceRevision"]):
        raise ValueError("linker case source")
    if any(type(row[k]) is not str or not re.fullmatch(r"[1-9][0-9]*", row[k]) for k in ("runId", "runAttempt")):
        raise ValueError("linker case run")
    if any(type(row[k]) is not str or not re.fullmatch(r"[0-9a-f]{64}", row[k]) for k in ("rustcImage", "rustLldImage")):
        raise ValueError("linker case image")
    if type(row["sourceImage"]) is not str or row["sourceImage"] not in {"unavailable", SOURCE_SHA}:
        raise ValueError("linker case input")
    if type(row["profile"]) is not str or row["profile"] not in {"default", "lld-link"} or row["gateTiming"] != "last-live-to-job-empty-upper-bound":
        raise ValueError("linker case profile")
    if type(row["linkerObserved"]) is not str or row["linkerObserved"] not in {"not-applicable", "verified", "unavailable"} or row["linkerExited"] != row["linkerObserved"]:
        raise ValueError("linker case witness")
    if (row["profile"] == "default") != (row["linkerObserved"] == "not-applicable"):
        raise ValueError("linker case witness")
    for key in ("loadedSectionIdentity", "cDependencyExercised", "abiQualified"):
        if row[key] is not False: raise ValueError("linker case limits")
    windows_tool_lifetime_receipt.validate(row["result"])
    if any(row["result"][key] != row[value] for key, value in (("host", "host"), ("testSourceRevision", "testSourceRevision"),
                                                              ("runId", "runId"), ("runAttempt", "runAttempt"), ("rustcImage", "rustcImage"))):
        raise ValueError("linker case binding")
    if row["exitUpperMs"] != "unavailable" and (type(row["exitUpperMs"]) is not int or not 0 <= row["exitUpperMs"] <= 86400000):
        raise ValueError("linker case timing")
    if row["within30Seconds"] is not within_30(row["result"], row["exitUpperMs"]):
        raise ValueError("linker case exit")
    if row["within30Seconds"] and row["sourceImage"] == "unavailable":
        raise ValueError("linker case input")
    if row["linkerObserved"] == "verified" and row["result"]["cleanup"] not in {"natural-empty", "abort-verified"}:
        raise ValueError("linker case witness")
    return row


def write(path, row):
    validate(row); path = Path(path); temporary = path.with_suffix(".tmp")
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    if path.exists(): raise ValueError("linker case receipt exists")
    os.replace(temporary, path)
    if validate(json.loads(path.read_bytes())) != row: raise ValueError("linker case receipt drift")
