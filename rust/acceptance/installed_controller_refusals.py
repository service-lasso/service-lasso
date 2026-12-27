"""Mutate real installed trial evidence. No synthetic success path."""
from copy import deepcopy
from pathlib import Path
from installed_linux import native
import sys

from installed_controller import identities, validate
from installed_rust import decode, digest, read, require


def controls(pin_file, receipt_file):
    raw = read(pin_file, 65536)
    report = decode(read(receipt_file, 131072))
    pins = decode(raw)
    hashes = identities(pins)
    require(report.keys() == {"qualified", "scope", "pinSetSha256", "hashes", "receipts"}
            and report["scope"] == f"{native().target}-installed-development"
            and report["pinSetSha256"] == digest(raw) and report["hashes"] == hashes
            and report["qualified"] is False, "unbound receipt")
    original = report["receipts"]
    validate(pins, hashes, original)
    foreign = "linux-arm64" if native().arch == "x64" else "linux-x64"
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
        lambda r: r["catalog"].update(target=foreign),
        lambda r: r["direct"]["returning"].update(target=foreign),
        lambda r: r["routes"].update(scope=foreign + "-local-archive-routing"),
        lambda r: r["reload"].update(scope=foreign + "-installed-reload"),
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
    require(len(sys.argv) == 3, "trusted pins and real installed receipt required")
    controls(Path(sys.argv[1]), Path(sys.argv[2]))
