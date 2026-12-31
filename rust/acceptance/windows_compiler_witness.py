"""Project one Cargo verbose test invocation to a path-free boolean."""
import re
from pathlib import Path


def matches(stderr, source, components):
    try:
        source = Path(source)
        manifest_dir = str(source.parent.parent).encode("utf-8")
        values = {name: str(path).encode("utf-8") for name, path in components.items()}
    except (UnicodeError, TypeError):
        return False
    if set(values) != {"lasso-api", "lasso-gateway"}:
        return False
    if any(not value or re.search(rb"[\s`'\"]", value) for value in (manifest_dir, *values.values())):
        return False
    matches = []
    for line in stderr.splitlines():
        line = line.strip()
        if not line.startswith(b"Running `") or not line.endswith(b"`"):
            continue
        if b" --crate-name windows_update " not in line or b" --test " not in line:
            continue
        if line.count(b" CARGO_MANIFEST_DIR=" + manifest_dir + b" ") != 1:
            continue
        if sum(line.count(b" " + path + b" ") for path in (b"tests/windows_update.rs", b"tests\\windows_update.rs")) != 1:
            continue
        if all(line.count(b" CARGO_BIN_EXE_" + name.encode() + b"=") == 1
               and line.count(b" CARGO_BIN_EXE_" + name.encode() + b"=" + value + b" ") == 1
               for name, value in values.items()):
            matches.append(line)
    return len(matches) == 1
