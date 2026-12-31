"""Read back an actual installed SDK run and prove changed observations are refused."""
from copy import deepcopy
from pathlib import Path
import sys

from installed_sdk import decode, inputs, read, require, validate


def controls(pins, receipt):
    _, identity, reference = inputs(pins)
    validate(receipt, identity, reference)
    count = 0

    def refuse(change):
        nonlocal count
        bad = deepcopy(receipt)
        change(bad)
        try:
            validate(bad, identity, reference)
        except ValueError:
            count += 1
            return
        raise AssertionError("altered SDK evidence accepted")

    for group in ("components", "helpers", "archives"):
        for name in identity[group]:
            refuse(lambda r: r[group].update({name: "0" * 64}))
    for key in ("tools", "templates", "resources", "denied"):
        refuse(lambda r: r["observed"][key].pop())
        refuse(lambda r: r["observed"][key].append(r["observed"][key][-1]))
        refuse(lambda r: r["observed"][key].append("unknown"))
        refuse(lambda r: r["observed"][key].reverse())
        refuse(lambda r: r["observed"].pop(key))
    refuse(lambda r: r.update(reference="0" * 64))
    refuse(lambda r: r.update(qualified=True))
    refuse(lambda r: r.update(qualified=0))
    refuse(lambda r: r.update(scope="release"))
    refuse(lambda r: r.update(extra=True))
    refuse(lambda r: r["observed"].update(extra=[]))
    print(f"PASS: {count} altered installed SDK receipts refused")


if __name__ == "__main__":
    require(len(sys.argv) == 3, "pins and SDK receipt required")
    controls(*(decode(read(Path(arg), 65536)) for arg in sys.argv[1:]))
