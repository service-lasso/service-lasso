"""Recheck routing and installed evidence against pinned sources before upload."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
import re
import runpy
import sys

recipe = runpy.run_path(str(Path(__file__).with_name("installed-hosts.py")))
require = recipe["require"]


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), "duplicate receipt member")
    return obj


def decode(raw):
    require(len(raw) <= 131072, "receipt limit")
    return json.loads(raw, object_pairs_hook=unique)


def verify(row, host, pins=None):
    expected = dict(qualified=False, target=host, sources=recipe["REVISIONS"],
                    scope="installed-operator-routing", installs=2, helpChecks=2,
                    versionChecks=4, refusals=6)
    hashes = row["hashes"]
    require(hashes.keys() == expected["sources"].keys()
            and all(re.fullmatch("[0-9a-f]{64}", value) for value in hashes.values())
            and len(set(hashes.values())) == 3, "archive identities")
    expected["hashes"] = hashes
    if host in ("linux-x64", "linux-arm64"):
        linux = row["linuxJourneys"]
        result = linux["installed"]
        require(result["scope"] == host + "-installed-development" and result["qualified"] is False
                and result["pinSetSha256"] == hashlib.sha256(pins).hexdigest(), "installed evidence")
        inputs = decode(pins)
        current = {**inputs["releases"]["current"], "tui": inputs["tui"]}
        require({k: v["sha256"] for k, v in current.items()} == hashes
                and {k: v["revision"] for k, v in current.items()} == expected["sources"],
                "routed archives differ")
        require({"before-" + k: v["revision"] for k, v in inputs["releases"]["prior"].items()}
                == recipe["PREVIOUS"], "prior revisions")
        recipe["verify_pair"](current, result)
        expected["linuxJourneys"] = dict(controls=37, previous=recipe["PREVIOUS"], installed=result)
    require(json.dumps(row, sort_keys=True) == json.dumps(expected, sort_keys=True),
            "wrong host or scope")


def controls(row, host, pins):
    verify(row, host, pins)
    changes = [
        lambda r: r.update(qualified=0),
        lambda r: r.update(target="other"),
        lambda r: r["sources"].update(core="0" * 40),
        lambda r: r["hashes"].pop("cli"),
        lambda r: r.update(refusals=5),
    ]
    if pins is not None:
        changes.extend([
            lambda r: r.pop("linuxJourneys"),
            lambda r: r["linuxJourneys"].update(controls=26),
            lambda r: r["hashes"].update(tui="0" * 64),
            lambda r: r["linuxJourneys"]["installed"].update(pinSetSha256="0" * 64),
            lambda r: r["linuxJourneys"]["installed"]["receipts"].pop("cancellation"),
            lambda r: r["linuxJourneys"]["installed"]["receipts"]["catalog"]["runs"].pop(),
        ])
    for change in changes:
        altered = deepcopy(row)
        change(altered)
        try:
            verify(altered, host, pins)
        except (ValueError, KeyError):
            continue
        raise ValueError("altered routing receipt accepted")
    return len(changes)


if __name__ == "__main__":
    require(len(sys.argv) == 4 and not sys.flags.optimize, "receipt, output, host required")
    receipt, output, target = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    raw = receipt.read_bytes()
    bound = (output / "pins.json").read_bytes() if target.startswith("linux-") else None
    row = decode(raw)
    if bound is not None:
        recorded = decode((output / "installed.json").read_bytes())
        require(json.dumps(recorded, sort_keys=True) == json.dumps(row["linuxJourneys"]["installed"], sort_keys=True),
                "installed evidence changed")
    for role, digest in row["hashes"].items():
        require(role in recipe["REVISIONS"], "unknown component")
        files = [p for p in (output / role).iterdir() if p.name.endswith((".zip", ".tar.gz"))]
        require(len(files) == 1 and recipe["pin"](files[0])["sha256"] == digest, "archive drift")
    count = controls(row, target, bound)
    require(receipt.read_bytes() == raw, "receipt changed")
    print(f"Checked host binding and {count} altered routing receipts")

