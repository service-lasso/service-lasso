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


def controller(sources, pins, output):
    recipe["check_sources"](sources)
    if pins is None:
        return None
    sys.path.insert(0, str(sources / "core/rust/acceptance"))
    import installed_controller
    import installed_sdk
    import installed_transports
    current = decode(pins)["releases"]["current"]
    sdk = recipe["sdk_inputs"](output, current)
    require(decode((output / "sdk-pins.json").read_bytes()) == sdk, "transport pin drift")
    _, identity, reference = installed_sdk.inputs(sdk)
    actual = installed_controller.identities(decode(pins))
    require(identity["components"].items() <= actual.items(), "different Core executables")
    return installed_controller.validate, actual, installed_transports.verify_all, identity, reference


def verify(row, host, pins, proof):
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
        validate, actual, verify_all, identity, reference = proof
        verify_all(linux["transports"], identity, reference)
        require(set(result) == {"qualified", "scope", "pinSetSha256", "hashes", "receipts"}
                and result["hashes"] == actual, "unexpected installed identities")
        validate(inputs, actual, result["receipts"])
        recipe["verify_pair"](current, result)
        expected["linuxJourneys"] = dict(controls=37, previous=recipe["PREVIOUS"], installed=result,
                                         transports=linux["transports"], transportControls=99)
    require(json.dumps(row, sort_keys=True) == json.dumps(expected, sort_keys=True),
            "wrong host or scope")


def controls(row, host, pins, proof):
    verify(row, host, pins, proof)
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
            lambda r: r["linuxJourneys"].pop("transports"),
            lambda r: r["linuxJourneys"]["transports"].pop("http"),
            lambda r: r["linuxJourneys"]["transports"]["http"]["comparisons"]["config"].update(
                fixtureDisposition="retained"),
            lambda r: r["linuxJourneys"]["transports"]["http"]["comparisons"]["discovery"]["passed"].pop(),
            lambda r: r["linuxJourneys"]["transports"]["http"]["continuity"].update(
                {"http-capacity-2": r["linuxJourneys"]["transports"]["http"]["continuity"]["http-capacity-1"]}),
            lambda r: r["linuxJourneys"].update(transportControls=0),
            lambda r: r["linuxJourneys"]["transports"]["sdk"]["components"].clear(),
            lambda r: r["linuxJourneys"]["transports"]["sdk"]["helpers"].clear(),
            lambda r: r["linuxJourneys"]["transports"]["rest"]["outsideNativeProof"].pop(),
            lambda r: r["linuxJourneys"]["transports"]["stdio"]["observed"]["tools"].pop(),
            lambda r: r["linuxJourneys"]["transports"].update(scope="other"),
            lambda r: r["linuxJourneys"]["installed"]["receipts"]["catalog"].update(target="other"),
            lambda r: r["linuxJourneys"]["installed"]["receipts"]["cancellation"]["runs"][0].update(executePosts=2),
            lambda r: r["linuxJourneys"]["installed"]["hashes"].update(extra="0" * 64),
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
            verify(altered, host, pins, proof)
        except (ValueError, KeyError):
            continue
        raise ValueError("altered routing receipt accepted")
    return len(changes)


if __name__ == "__main__":
    require(len(sys.argv) == 5 and not sys.flags.optimize, "receipt, output, host, sources required")
    receipt, output, target = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
    raw = receipt.read_bytes()
    bound = (output / "pins.json").read_bytes() if target.startswith("linux-") else None
    row = decode(raw)
    if bound is not None:
        transport = decode((output / "transports.json").read_bytes())
        require(json.dumps(transport, sort_keys=True) == json.dumps(row["linuxJourneys"]["transports"], sort_keys=True),
                "transport evidence changed")
        recorded = decode((output / "installed.json").read_bytes())
        require(json.dumps(recorded, sort_keys=True) == json.dumps(row["linuxJourneys"]["installed"], sort_keys=True),
                "installed evidence changed")
    for role, digest in row["hashes"].items():
        require(role in recipe["REVISIONS"], "unknown component")
        files = [p for p in (output / role).iterdir() if p.name.endswith((".zip", ".tar.gz"))]
        require(len(files) == 1 and recipe["pin"](files[0])["sha256"] == digest, "archive drift")
    sources = Path(sys.argv[4]).resolve(strict=True)
    count = controls(row, target, bound, controller(sources, bound, output.resolve(strict=True)))
    recipe["check_sources"](sources)
    require(receipt.read_bytes() == raw, "receipt changed")
    print(f"Checked host binding and {count} altered routing receipts")
