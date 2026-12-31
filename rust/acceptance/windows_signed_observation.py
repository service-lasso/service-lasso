"""Closed non-qualifying projection of held signed-build observations."""
import json
import os
from pathlib import Path
import re


FIELDS = {"qualified", "scope", "host", "testSourceRevision", "runId", "runAttempt", "coreRevision",
          "coreArchive", "launcherImage", "apiImage", "gatewayImage", "custodianImage", "testImage",
          "package", "profile", "launcherName", "testTarget", "testName", "physicalShape", "componentNames", "componentParents", "componentShapes", "componentAncestry", "reportedApiImage", "reportedGatewayImage",
          "archiveEquality", "siblingsHeld", "sourceAndParentsHeld", "compilerInvocation"}
SHAPES = {"debug", "release", "deps", "build", "target", "incremental", ".fingerprint", "lasso-api",
          "lasso_api", "test", "tests", "bin", "artifacts", "out", "windows_update", "native-triple",
          "hex", "named-hex", "other", "overflow"}


def validate(row):
    if type(row) is not dict or set(row) != FIELDS or row["qualified"] is not False:
        raise ValueError("signed observation fields")
    if type(row["host"]) is not str or row["host"] not in {"win32-x64", "win32-arm64"} or row["scope"] != row["host"] + "-signed-release-observation":
        raise ValueError("signed observation host")
    if any(type(row[k]) is not str or not re.fullmatch(r"[0-9a-f]{40}", row[k]) for k in ("testSourceRevision", "coreRevision")):
        raise ValueError("signed observation source")
    if any(type(row[k]) is not str or not re.fullmatch(r"[1-9][0-9]*", row[k]) for k in ("runId", "runAttempt")):
        raise ValueError("signed observation run")
    if any(type(row[k]) is not str or not re.fullmatch(r"[0-9a-f]{64}", row[k]) for k in
           ("coreArchive", "launcherImage", "apiImage", "gatewayImage", "custodianImage", "testImage", "reportedApiImage", "reportedGatewayImage")):
        raise ValueError("signed observation hashes")
    if row["package"] != "lasso-api" or row["profile"] != "native-release" or row["launcherName"] != "service-lasso.exe" or row["testTarget"] != "windows_update" or type(row["testName"]) is not str or row["testName"] not in {"exact-test-name", "hashed-test-name", "other"}:
        raise ValueError("signed observation profile")
    if type(row["physicalShape"]) is not list or len(row["physicalShape"]) > 8 or any(type(x) is not str or x not in SHAPES for x in row["physicalShape"]):
        raise ValueError("signed observation shape")
    for key, allowed in (("componentNames", {"exact", "hashed", "other"}), ("componentParents", {"expected", "other"}), ("componentAncestry", {"under-target", "outside-target"})):
        if type(row[key]) is not dict or set(row[key]) != {"api", "gateway"} or any(type(v) is not str or v not in allowed for v in row[key].values()):
            raise ValueError("signed observation components")
    if type(row["componentShapes"]) is not dict or set(row["componentShapes"]) != {"api", "gateway"} or any(type(parts) is not list or len(parts) > 8 or any(type(x) is not str or x not in SHAPES for x in parts) for parts in row["componentShapes"].values()):
        raise ValueError("signed observation component shapes")
    if type(row["archiveEquality"]) is not dict or set(row["archiveEquality"]) != {"api", "gateway", "custodian"} or any(type(v) is not bool for v in row["archiveEquality"].values()):
        raise ValueError("signed observation equality")
    if type(row["siblingsHeld"]) is not dict or set(row["siblingsHeld"]) != {"custodian", "processFixture", "recoveryFixture"} or any(type(v) is not bool for v in row["siblingsHeld"].values()):
        raise ValueError("signed observation siblings")
    if row["sourceAndParentsHeld"] is not True or type(row["compilerInvocation"]) is not bool:
        raise ValueError("signed observation custody")
    return row


def write(path, row):
    validate(row)
    path = Path(path); temporary = path.with_suffix(".tmp")
    with temporary.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    os.replace(temporary, path)
    validate(json.loads(path.read_bytes()))
