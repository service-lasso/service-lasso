"""Closed location-only attribution for interrupted-update reopen failure."""
import json

STAGES = frozenset({"gateway-acquisition", "ready-event", "baseline-child", "journal", "replay", "data"})


def project(stage):
    if type(stage) is not str or stage not in STAGES:
        raise ValueError("invalid reopen substage")
    return {"qualified": False, "scope": "interrupted-update-reopen-substage", "substage": stage}


def write(path, stage):
    row = project(stage)
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":"))
        stream.write("\n")
