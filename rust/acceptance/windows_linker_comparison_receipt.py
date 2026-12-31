"""Strict diagnostic-only paired native linker comparison receipt."""
import json
import hashlib
import os
from pathlib import Path
import re

import windows_tool_lifetime_receipt

FIELDS = {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt", "rustcImage", "rustcRelease",
          "rustcCommit", "rustcHost", "rustLldImage", "rustLldVersion", "sourceImage", "sourceBytesSame", "environmentSame",
          "outputPathsDistinct", "onlyArgumentDelta", "baseline", "alternative", "baselineWithin30Seconds",
          "alternativeWithin30Seconds", "baselineExitUpperMs", "alternativeExitUpperMs", "gateTiming", "naturalTiming", "bundledLinkerObserved", "bundledLinkerExited", "favorableAlternative",
          "loadedSectionIdentity", "cDependencyExercised", "abiQualified", "productionQualified", "fixtureDisposition"}


def within_30(row, upper):
    return (row["rootExit"] == "zero" and row["compiledImage"] != "unavailable" and row["naturalJobExit"] is True
            and type(upper) is int and 0 <= upper <= 30000 and row["failure"] == "none")


def validate(row):
    if type(row) is not dict or set(row) != FIELDS or row["qualified"] is not False:
        raise ValueError("linker comparison fields")
    host = row["host"]
    triples = {"win32-x64": "x86_64-pc-windows-msvc", "win32-arm64": "aarch64-pc-windows-msvc"}
    if type(host) is not str or host not in triples or row["scope"] != host + "-generated-linker-comparison" or row["rustcHost"] != triples[host]:
        raise ValueError("linker comparison host")
    if type(row["testSourceRevision"]) is not str or not re.fullmatch(r"[0-9a-f]{40}", row["testSourceRevision"]):
        raise ValueError("linker comparison source")
    if any(type(row[k]) is not str or not re.fullmatch(r"[1-9][0-9]*", row[k]) for k in ("runId", "runAttempt")):
        raise ValueError("linker comparison run")
    if any(type(row[k]) is not str or not re.fullmatch(r"[0-9a-f]{64}", row[k]) for k in ("rustcImage", "rustLldImage")):
        raise ValueError("linker comparison image")
    if type(row["rustcCommit"]) is not str or not re.fullmatch(r"[0-9a-f]{40}", row["rustcCommit"]):
        raise ValueError("linker comparison compiler")
    if any(type(row[k]) is not str or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-.][A-Za-z0-9.]+)?", row[k]) for k in ("rustcRelease", "rustLldVersion")):
        raise ValueError("linker comparison version")
    if row["gateTiming"] != "last-live-to-job-empty-upper-bound" or row["naturalTiming"] != "post-output-observation":
        raise ValueError("linker comparison timing scope")
    if row["sourceImage"] != hashlib.sha256(b"fn main() {}\n").hexdigest():
        raise ValueError("linker comparison source image")
    for key in ("sourceBytesSame", "environmentSame", "outputPathsDistinct", "onlyArgumentDelta"):
        if row[key] is not True: raise ValueError("linker comparison inputs")
    for key in ("loadedSectionIdentity", "cDependencyExercised", "abiQualified", "productionQualified"):
        if row[key] is not False: raise ValueError("linker comparison limits")
    windows_tool_lifetime_receipt.validate(row["baseline"])
    if any(row["baseline"][key] != row[value] for key, value in (("host", "host"), ("testSourceRevision", "testSourceRevision"),
                                                                     ("runId", "runId"), ("runAttempt", "runAttempt"), ("rustcImage", "rustcImage"))):
        raise ValueError("linker comparison baseline binding")
    for key in ("baselineExitUpperMs", "alternativeExitUpperMs"):
        if row[key] != "unavailable" and (type(row[key]) is not int or not 0 <= row[key] <= 86400000):
            raise ValueError("linker comparison timing")
    if row["baselineWithin30Seconds"] is not within_30(row["baseline"], row["baselineExitUpperMs"]):
        raise ValueError("linker comparison baseline exit")
    alternate = row["alternative"]
    if type(alternate) is not dict:
        raise ValueError("linker comparison alternative")
    windows_tool_lifetime_receipt.validate(alternate)
    if any(alternate[key] != row[value] for key, value in (("host", "host"), ("testSourceRevision", "testSourceRevision"),
                                                          ("runId", "runId"), ("runAttempt", "runAttempt"), ("rustcImage", "rustcImage"))):
        raise ValueError("linker comparison alternative binding")
    if alternate["cleanup"] not in {"natural-empty", "abort-verified"} or alternate["fixtureDisposition"] != "removed":
        raise ValueError("linker comparison alternative custody")
    if row["alternativeWithin30Seconds"] is not within_30(alternate, row["alternativeExitUpperMs"]):
        raise ValueError("linker comparison alternative exit")
    if row["bundledLinkerObserved"] not in {"verified", "unavailable"} or row["bundledLinkerExited"] not in {"verified", "unavailable"}:
        raise ValueError("linker comparison witness")
    if row["bundledLinkerObserved"] != row["bundledLinkerExited"]:
        raise ValueError("linker comparison witness")
    favorable = within_30(alternate, row["alternativeExitUpperMs"]) and row["bundledLinkerObserved"] == "verified"
    if row["favorableAlternative"] is not favorable:
        raise ValueError("linker comparison conclusion")
    if row["baseline"]["cleanup"] not in {"natural-empty", "abort-verified"} or row["baseline"]["fixtureDisposition"] != "removed":
        raise ValueError("linker comparison baseline custody")
    if row["fixtureDisposition"] not in {"removed", "ephemeral-not-exported"}:
        raise ValueError("linker comparison fixture")
    return row


def write(path, row):
    validate(row); path = Path(path); temporary = path.with_suffix(".tmp")
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    if path.exists(): raise ValueError("linker comparison exists")
    os.replace(temporary, path)
    if validate(json.loads(path.read_bytes())) != row: raise ValueError("linker comparison drift")
