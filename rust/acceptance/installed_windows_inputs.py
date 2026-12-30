"""Strict Windows Core archive identity check; no execution or qualification claim."""
from hashlib import sha256
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "launcher" / "packaging"))
from build import TARGETS, native
from qualify import files

LIMIT = 256 * 1024 * 1024
COMPONENTS = {"lasso-api", "lasso-gateway", "lasso-process-custodian"}


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(raw):
    return sha256(raw).hexdigest()


def decode(raw):
    def unique(pairs):
        row = dict(pairs)
        require(len(row) == len(pairs), "duplicate field")
        return row
    def invalid(_):
        raise ValueError("invalid constant")
    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid)


def core(pin, target):
    require(target in ("win32-x64", "win32-arm64"), "Windows target")
    require(type(pin) is dict and set(pin) == {"path", "sha256", "version", "revision"}, "pin fields")
    require(type(pin["revision"]) is str and re.fullmatch(r"[0-9a-f]{40}", pin["revision"])
            and type(pin["version"]) is str and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+-]{0,127}", pin["version"])
            and type(pin["sha256"]) is str and re.fullmatch(r"[0-9a-f]{64}", pin["sha256"]), "pin identity")
    path = Path(pin["path"])
    require(path.is_absolute() and not path.is_symlink() and path.is_file(), "archive path")
    with path.open("rb") as stream:
        raw = stream.read(LIMIT + 1)
    require(0 < len(raw) <= LIMIT and digest(raw) == pin["sha256"], "archive digest")
    held = files(raw)
    names = {name + ".exe" for name in COMPONENTS | {"service-lasso"}} | {"core-components.json", "core-provenance.json"}
    require(set(held) == names, "archive inventory")
    for name, (payload, mode) in held.items():
        require(mode == (0o644 if name.endswith(".json") else 0o755), "archive mode")
        if name.endswith(".exe"):
            native(payload, target)
    triple, host = TARGETS[target]
    component_hashes = {name: digest(held[name + ".exe"][0]) for name in COMPONENTS}
    manifest = {"schemaVersion": 1, "version": pin["version"], "sourceRevision": pin["revision"],
                "host": host, "components": component_hashes}
    manifest_raw = held["core-components.json"][0]
    require(json.dumps(decode(manifest_raw), sort_keys=True) == json.dumps(manifest, sort_keys=True),
            "component manifest")
    all_hashes = {name: digest(payload) for name, (payload, _) in held.items() if name != "core-provenance.json"}
    provenance = {"schemaVersion": 1, "classification": "source-built-native-core-distribution",
                  "productionAdmission": False, "version": pin["version"], "sourceRevision": pin["revision"],
                  "target": target, "host": host, "triple": triple, "componentManifestSha256": digest(manifest_raw),
                  "files": all_hashes, "languageRuntimes": []}
    # Compare JSON encodings so true/1 and false/0 cannot be confused.
    require(json.dumps(decode(held["core-provenance.json"][0]), sort_keys=True) == json.dumps(provenance, sort_keys=True),
            "core provenance")
    return all_hashes
