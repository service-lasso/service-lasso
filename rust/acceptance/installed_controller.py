"""One Linux development candidate, all installed journeys. No release authority."""
from installed_linux import native
import json
from pathlib import Path
import sys

import installed_cancellation
import installed_catalog
import installed_reload
import installed_routes
import installed_suite
import installed_suite_refusals
import rust_channel
from installed_rust import COMPONENTS, LIMIT, decode, digest, read, require, same, verify

STAGES = ["baseline", "trial-refused", "activated", "recovered", "recovered-again", "rolled-back"]
CHECKS = ["rest", "mcp-read", "mcp-denial", "cli-list", "cli-denial", "start-stop",
          "replay", "live-tui", "worker-recovery", "eof"]


def identities(pins):
    require(pins.keys() == {"releases", "fixtures", "tui"}, "input fields")
    pairs = pins["releases"]
    require(pairs.keys() == {"prior", "current"}, "release identities")
    verify(pairs["prior"])
    files = verify(pairs["current"])
    hashes = {name: digest(files[name]) for name in COMPONENTS | {rust_channel.CLI}}
    hashes[rust_channel.TUI] = digest(installed_suite.extract(pins["tui"]))
    require(pins["fixtures"].keys() == rust_channel.FIXTURES, "fixture set")
    for key, pin in pins["fixtures"].items():
        data = read(Path(pin["path"]), LIMIT)
        require(native().image(data), "fixture image")
        hashes[key] = digest(data)
        require(hashes[key] == pin["sha256"], "fixture bytes")
    return hashes


def validate(pins, hashes, receipts):
    require(receipts.keys() == {"direct", "routes", "catalog", "reload", "refusals", "cancellation"}, "journey set")
    pair = pins["releases"]["current"]
    tui = pins["tui"]
    direct = receipts["direct"]
    signed = direct["signed"]
    require(direct.keys() == {"qualified", "scope", "tuiRevision", "tuiArchive", "returning", "signed"}
            and direct["scope"] == f"{native().target}-development-archives"
            and direct["qualified"] is False and direct["tuiRevision"] == tui["revision"]
            and direct["tuiArchive"] == tui["sha256"], "TUI source")
    stages = signed["stages"]
    require(signed.keys() == {"qualified", "scope", "hashes", "revisions", "stages",
                              "retainedPane", "cliReads", "closed"}
            and signed["scope"] == f"{native().target}-rust-source-channel"
            and signed["qualified"] is False and same(signed["hashes"], hashes)
            and signed["revisions"] == {k: v["revision"] for k, v in pair.items()}
            and signed["closed"] is True and signed["retainedPane"] is True
            and type(signed["cliReads"]) is int and signed["cliReads"] == 6
            and [row[0] for row in stages] == STAGES, "signed recovery")
    previous = 0
    for _, counter in stages:
        require(type(counter) is int and counter > previous, "channel progression")
        previous = counter
    for kind, result in [("direct", direct["returning"]), ("catalog", receipts["catalog"])]:
        require(result.keys() == {"qualified", "kind", "target", "runs", "tuiDevelopment", "checks"}
                and result["qualified"] is False and result["target"] == native().target
                and result["kind"] == "source-archives" and result["checks"] == CHECKS
                and result["tuiDevelopment"] == tui["binarySha256"], "installed scope")
        visits = []
        for label in ("prior", "current", "prior"):
            visit = {role: {k: pin[k] for k in ("sha256", "version", "revision")}
                     for role, pin in pins["releases"][label].items()}
            if label == "current" and kind == "catalog":
                visit["catalogLaunch"] = dict(cli=pair["cli"]["sha256"], tui=tui["sha256"])
            visits.append(visit)
        require(same(result["runs"], visits), "installed identities")
    require(same(receipts["routes"], dict(qualified=False, scope=f"{native().target}-local-archive-routing",
                                          coldInstalls=2, versionChecks=2, helpChecks=2, refusals=6)),
            "cold operator cache")
    require(same(receipts["refusals"], 9), "archive refusals")
    sizes = [dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                  terminalRestored=True, columns=c, rows=r, stableOwner=True, effects=1, closed=True,
                  undeclaredDenied=True) for c, r in ((80, 24), (120, 36))]
    require(same(receipts["reload"], dict(qualified=False, scope=f"{native().target}-installed-reload", runs=sizes,
                                          coreArchive=pair["core"]["sha256"], tuiArchive=tui["sha256"],
                                          processFixture=hashes["lasso-process-fixture"])), "keyboard runs")

    trials = [dict(kind=kind, status="cancelled", lostReply=lost, executePosts=1, cancelPosts=1,
                   declinedReviewNoPost=True, sameRootRead=True, liveProcessHandlesDrained=2,
                   noRepeatedCancellation=True, nativeKeyboard=True, terminalRestored=True,
                   columns=cols, rows=rows)
              for kind in ("action", "setup") for cols, rows in ((80, 24), (120, 36))
              for lost in (False, True)]
    require(same(receipts["cancellation"], dict(qualified=False,
                 scope=f"{native().target}-installed-cancellation", runs=trials, interruptedDriverExits=7,
                 coreArchive=pair["core"]["sha256"], cliArchive=pair["cli"]["sha256"],
                 tuiArchive=tui["sha256"])), "installed cancellation")


def run(pin_file, repo):
    require(sys.flags.optimize == 0, "assertions required")
    raw = read(pin_file, 65536)
    pins = decode(raw)
    hashes = identities(pins)
    rows = {}
    for name, driver in [
        ("refusals", installed_suite_refusals.check),
        ("routes", installed_routes.exercise),
        ("catalog", installed_catalog.run),
        ("direct", installed_suite.run),
        ("cancellation", lambda p: installed_cancellation.run(p, repo)),
        ("reload", lambda p: installed_reload.run(p, repo)),
    ]:
        require(read(pin_file, 65536) == raw, "pin set changed")
        rows[name] = driver(decode(raw))
        require(read(pin_file, 65536) == raw and identities(pins) == hashes, "changed candidate")
    validate(pins, hashes, rows)
    return dict(qualified=False, scope=f"{native().target}-installed-development", pinSetSha256=digest(raw),
                hashes=hashes, receipts=rows)


if __name__ == "__main__":
    require(len(sys.argv) == 3, "trusted pins and TUI repository required")
    print(json.dumps(run(Path(sys.argv[1]), Path(sys.argv[2]))))
