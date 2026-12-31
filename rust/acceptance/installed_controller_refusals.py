"""Mutate real installed trial evidence. No synthetic success path."""
import os
import tempfile
from copy import deepcopy
from pathlib import Path
import sys

if __name__ == "__main__":
    if not sys.flags.isolated or not sys.dont_write_bytecode:
        raise SystemExit("invoke with python3 -I -B")
    _cache = tempfile.TemporaryDirectory(prefix="installed-refusals-pycache-")
    sys.pycache_prefix = _cache.name
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    for _key in list(os.environ):
        if _key.startswith("GIT_") or _key in ("PYTHONPATH", "PYTHONHOME"):
            del os.environ[_key]
    os.environ["PYTHONPYCACHEPREFIX"] = _cache.name

from installed_controller import identities, source_identity, validate
from installed_rust import decode, digest, read, require


def controls(pin_file, receipt_file, revision):
    source_identity(revision)
    raw = read(pin_file, 65536)
    report = decode(read(receipt_file, 131072))
    pins = decode(raw)
    hashes = identities(pins)
    require(report.keys() == {"qualified", "scope", "pinSetSha256", "testSourceRevision", "hashes", "receipts"}
            and report["scope"] == "linux-x64-installed-development"
            and report["pinSetSha256"] == digest(raw) and report["testSourceRevision"] == revision
            and report["hashes"] == hashes
            and report["qualified"] is False, "unbound receipt")
    original = report["receipts"]
    validate(pins, hashes, original)
    mutations = [
        lambda r: r.pop("cancellation"),
        lambda r: r["cancellation"].update(interruptedDriverExits=4),
        lambda r: r["cancellation"].update(qualified=True),
        lambda r: r["cancellation"].update(cliArchive="wrong"),
        lambda r: r["cancellation"]["runs"].pop(),
        lambda r: r["cancellation"]["runs"].__setitem__(7, r["cancellation"]["runs"][6]),
        lambda r: r["cancellation"]["runs"][0].update(cancelPosts=True),
        lambda r: r["cancellation"]["runs"][1].update(executePosts=2),
        lambda r: r["cancellation"]["runs"][2].update(liveProcessHandlesDrained=1),
        lambda r: r["cancellation"]["runs"][3].update(sameRootRead=False),
        lambda r: r["cancellation"]["runs"][4].update(terminalRestored=False),
        lambda r: r["cancellation"]["runs"][0].update(kind="setup"),
        lambda r: r["cancellation"]["runs"][0].update(status="succeeded"),
        lambda r: r["cancellation"]["runs"][0].update(declinedReviewNoPost=False),
        lambda r: r["cancellation"]["runs"][0].update(noRepeatedCancellation=False),
        lambda r: r["direct"].update(scope="released"),
        lambda r: r["direct"]["signed"].update(scope="released"),
        lambda r: r["direct"].update(extra=True),
        lambda r: r["direct"]["signed"].update(extra=True),
        lambda r: r["direct"]["returning"].update(extra=True),
        lambda r: r["catalog"].update(extra=True),
        lambda r: r.pop("routes"),
        lambda r: r["routes"].update(coldInstalls=0),
        lambda r: r["catalog"]["runs"][1].pop("catalogLaunch"),
        lambda r: r["catalog"]["runs"].pop(),
        lambda r: r["catalog"]["runs"][1]["catalogLaunch"].update(tui="0"*64),
        lambda r: r["catalog"]["checks"].remove("mcp-denial"),
        lambda r: r["direct"]["returning"]["runs"][2]["core"].update(version="mismatch"),
        lambda r: r["direct"]["signed"].update(retainedPane=1),
        lambda r: r["direct"]["signed"]["stages"].reverse(),
        lambda r: r["direct"]["signed"]["stages"][1].__setitem__(1, 0),
        lambda r: r["direct"]["signed"]["hashes"].update(extra="unrecognized"),
        lambda r: r["direct"].update(qualified=True),
        lambda r: r["reload"]["runs"][1].update(effects=True),
        lambda r: r["reload"]["runs"][0].update(stableOwner=False),
        lambda r: r["reload"]["runs"].pop(),
        lambda r: r.update(refusals=8),
    ]
    for index, mutate in enumerate(mutations):
        rows = deepcopy(original)
        mutate(rows)
        try:
            validate(pins, hashes, rows)
        except (ValueError, KeyError):
            continue
        raise ValueError(f"accepted altered journey {index}")
    print(f"PASS: {len(mutations)} altered installed receipts refused")


if __name__ == "__main__":
    require(len(sys.argv) == 4, "trusted pins, real installed receipt and test source revision required")
    controls(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
