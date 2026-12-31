"""Select exact Cargo test and component artifacts without exposing paths."""
import json
import os
from pathlib import Path

NAMES = {"windows_update": "test", "lasso-api": "bin", "lasso-gateway": "bin"}


def select(raw, package_id, target_sources):
    selected = {name: [] for name in NAMES}
    for line in raw.splitlines():
        try:
            message = json.loads(line)
        except (ValueError, UnicodeDecodeError):
            raise ValueError("cargo message malformed") from None
        if not isinstance(message, dict) or message.get("reason") != "compiler-artifact":
            continue
        target = message.get("target")
        if not isinstance(target, dict) or message.get("package_id") != package_id:
            continue
        name = target.get("name")
        if name not in selected:
            continue
        if target.get("kind") != [NAMES[name]] or not isinstance(message.get("executable"), str):
            continue
        if not os.path.samefile(target.get("src_path", ""), target_sources[name]):
            raise ValueError("cargo target source mismatch")
        selected[name].append(Path(message["executable"]))
    if any(len(value) != 1 for value in selected.values()):
        raise ValueError("cargo artifact selection")
    return {name: values[0] for name, values in selected.items()}


def package(raw, manifest, test_source):
    metadata = json.loads(raw)
    matches = [row for row in metadata.get("packages", []) if row.get("name") == "lasso-api"
               and os.path.samefile(row.get("manifest_path", ""), manifest)]
    if len(matches) != 1 or not isinstance(matches[0].get("id"), str):
        raise ValueError("cargo package identity")
    found = {name: [] for name in NAMES}
    for target in matches[0].get("targets", []):
        name = target.get("name")
        if name in found and target.get("kind") == [NAMES[name]] and isinstance(target.get("src_path"), str):
            found[name].append(target["src_path"])
    if any(len(items) != 1 for items in found.values()) or not os.path.samefile(found["windows_update"][0], test_source):
        raise ValueError("cargo target identity")
    return matches[0]["id"], {name: Path(items[0]) for name, items in found.items()}
