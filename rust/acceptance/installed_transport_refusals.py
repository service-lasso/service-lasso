"""Recheck a fresh local installed transport run, including its nested SDK evidence."""
from copy import deepcopy
from pathlib import Path
import sys

from installed_sdk import decode, inputs, read, require
from installed_sdk_refusals import controls
from installed_transports import verify_all


def check(pins, receipt):
    _, identity, reference = inputs(pins)
    verify_all(receipt, identity, reference)
    controls(pins, receipt["sdk"])
    count = 0

    def refuse(change):
        nonlocal count
        bad = deepcopy(receipt)
        change(bad)
        try:
            verify_all(bad, identity, reference)
        except ValueError:
            count += 1
            return
        raise AssertionError("changed transport observations accepted")

    refuse(lambda r: r.pop("http"))
    refuse(lambda r: r["http"].update(qualified=True))
    refuse(lambda r: r["http"]["outside"].clear())
    for name in receipt["http"]["comparisons"]:
        refuse(lambda r: r["http"]["comparisons"].pop(name))
        refuse(lambda r: r["http"]["comparisons"][name].update(ok=1))
    for name in ("config", "discovery"):
        refuse(lambda r: r["http"]["comparisons"][name]["passed"].pop())
        refuse(lambda r: r["http"]["comparisons"][name]["outsideNativeProof"].pop())
    refuse(lambda r: r["http"]["comparisons"]["config"].update(fixtureDisposition="retained"))
    refuse(lambda r: r["http"]["comparisons"]["diagnostics-bundle"].update(refusals=8))
    for name in receipt["http"]["continuity"]:
        refuse(lambda r: r["http"]["continuity"].pop(name))
        refuse(lambda r: r["http"]["continuity"][name].update(trial=""))
        refuse(lambda r: r["http"]["continuity"][name].update(ok=1))
    refuse(lambda r: r["http"]["continuity"].update(
        {"http-capacity-3": r["http"]["continuity"]["http-capacity-2"]}))
    refuse(lambda r: r["http"]["continuity"]["resume"].update(workerRecovered=False))
    refuse(lambda r: r["http"]["continuity"]["mcp-http-continuity"].update(reconnected=3))
    refuse(lambda r: r["http"]["continuity"]["http-capacity-2"].update(held=127))
    for field in ("tools", "resources", "templates"):
        refuse(lambda r: r["stdio"]["observed"][field].pop())
        refuse(lambda r: r["stdio"]["observed"][field].__setitem__(0, "unobserved"))
        refuse(lambda r: r["stdio"].update({field: 0}))
    for field in receipt["viewer"]:
        refuse(lambda r: r["viewer"].update({field: False}))
    for field in ("passed", "outsideNativeProof"):
        refuse(lambda r: r["rest"][field].pop())
    refuse(lambda r: r["rest"].update(referenceDigest="0" * 64))
    refuse(lambda r: r["rest"].update(qualified=True))
    refuse(lambda r: r["sdk"]["observed"]["tools"].pop())
    refuse(lambda r: r["sdk"]["components"].clear())
    refuse(lambda r: r.update(qualified=True))
    refuse(lambda r: r.update(qualified=0))
    refuse(lambda r: r.pop("stdio"))
    refuse(lambda r: r.pop("sdk"))
    refuse(lambda r: r.pop("rest"))
    refuse(lambda r: r.pop("viewer"))
    refuse(lambda r: r.update(extra=True))
    print(f"PASS: {count} altered transport receipts refused")


if __name__ == "__main__":
    require(len(sys.argv) == 3, "pins and transport receipt required")
    check(*(decode(read(Path(arg), 65536)) for arg in sys.argv[1:]))
