"""Recheck a native Windows development receipt and reject altered copies."""
import json
import os
from pathlib import Path
import runpy
import sys

RECIPE = Path(__file__).resolve().parents[1]
recipe = runpy.run_path(str(RECIPE / "scripts/installed-hosts.py"))
# #2563's integrated develop candidate; the independent routing matrix retains
# its own historical pin and is not altered by this Windows-specific driver.
recipe["REVISIONS"]["core"] = "fe28a9213e00c75c9e323b9426e0a6c1e84f7e3c"
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
from windows_journey_receipt import controls


def decode(path, limit):
    def unique(items):
        result = dict(items)
        if len(result) != len(items):
            raise ValueError("duplicate receipt field")
        return result
    raw = path.read_bytes()
    if not 0 < len(raw) <= limit:
        raise ValueError("receipt size")
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid constant")))


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.flags.optimize:
        raise SystemExit("receipt, output and native host required")
    receipt, output, target = Path(sys.argv[1]), Path(sys.argv[2]).resolve(strict=True), sys.argv[3]
    raw = receipt.read_bytes()
    row, pins = decode(receipt, 131072), decode(output / "pins.json", 65536)
    revisions = {**recipe["REVISIONS"], **recipe["PREVIOUS"]}
    count = controls(row, pins, output, target, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                     os.environ["GITHUB_RUN_ATTEMPT"], revisions)
    if receipt.read_bytes() != raw:
        raise ValueError("receipt changed")
    print(f"Checked native development receipt and rejected {count} altered receipts")
