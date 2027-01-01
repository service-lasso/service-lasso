"""Recheck a native Windows development receipt and reject altered copies."""
import json
import hashlib
import os
from pathlib import Path
import runpy
import sys

RECIPE = Path(__file__).resolve().parents[1]
recipe = runpy.run_path(str(RECIPE / "scripts/installed-hosts.py"))
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
import installed_windows_candidate as candidate
candidate.apply(recipe)
from windows_journey_receipt import controls
import windows_partial_progress
import windows_reload_relay_evidence
import windows_core_linker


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


def verify_relay_artifacts(output, row, binding):
    keyboard_path, relay_path = output / "keyboard-progress.json", output / "relay-proof.json"
    keyboard_raw, relay_raw = keyboard_path.read_bytes(), relay_path.read_bytes()
    keyboard, relay = decode(keyboard_path, 131072), decode(relay_path, 131072)
    windows_partial_progress.validate(keyboard, binding)
    windows_reload_relay_evidence.validate_receipt(relay, keyboard)
    if (json.dumps(keyboard["baseline"], sort_keys=True) != json.dumps(row["keyboardReload"]["baseline"], sort_keys=True)
            or json.dumps(keyboard["runs"], sort_keys=True) != json.dumps(row["keyboardReload"]["runs"], sort_keys=True)):
        raise ValueError("relay keyboard result mismatch")
    if keyboard_path.read_bytes() != keyboard_raw or relay_path.read_bytes() != relay_raw:
        raise ValueError("receipt changed")


def verify_core_linker_artifact(output, target, source, core, run_id, attempt, expected):
    if target != 'win32-arm64':
        if expected is not None: raise ValueError('Core linker receipt unavailable')
        return
    path = output / 'core-linker-provenance.json'
    raw = path.read_bytes()
    windows_core_linker.validate(decode(path, 8192), source, core, run_id, attempt)
    if path.read_bytes() != raw or hashlib.sha256(raw).hexdigest() != expected:
        raise ValueError('Core linker receipt changed')


if __name__ == "__main__":
    if len(sys.argv) != 4 or sys.flags.optimize:
        raise SystemExit("receipt, output and native host required")
    receipt, output, target = Path(sys.argv[1]), Path(sys.argv[2]).resolve(strict=True), sys.argv[3]
    raw = receipt.read_bytes()
    row, pins = decode(receipt, 131072), decode(output / "pins.json", 65536)
    revisions = {**recipe["REVISIONS"], **recipe["PREVIOUS"], "tui-builder": candidate.BUILDER}
    count = controls(row, pins, output, target, os.environ["TEST_SOURCE_SHA"], os.environ["GITHUB_RUN_ID"],
                     os.environ["GITHUB_RUN_ATTEMPT"], revisions)
    binding = windows_partial_progress.binding(pins, output, target, os.environ["TEST_SOURCE_SHA"],
                    os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"], revisions, row["producer"])
    verify_relay_artifacts(output, row, binding)
    verify_core_linker_artifact(output, target, os.environ['TEST_SOURCE_SHA'], recipe['REVISIONS']['core'],
                                os.environ['GITHUB_RUN_ID'], os.environ['GITHUB_RUN_ATTEMPT'], row['coreLinkerReceiptSha256'])
    if receipt.read_bytes() != raw:
        raise ValueError("receipt changed")
    print(f"Checked native development receipt and rejected {count} altered receipts")
