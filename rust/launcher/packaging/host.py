"""Refuse a missing, duplicate, or non-native launcher matrix entry."""
import re
import sys

from build import ROOT, TARGETS, observed, tool


def validate(workflow, current, triple, suffix, revision):
    rows = re.findall(
        r"^ +- \{os: ([\w.-]+), target: ([\w-]+), triple: ([\w-]+), suffix: '([^']*)'\}$",
        workflow, re.MULTILINE)
    if len(rows) != len(TARGETS) or {row[1] for row in rows} != set(TARGETS):
        raise ValueError("incomplete launcher matrix")
    for _, target, rust, ext in rows:
        if rust != TARGETS[target][0] or ext != (".exe" if target.startswith("win32-") else ""):
            raise ValueError("inconsistent native image or suffix")
    if (current != observed() or TARGETS[current][0] != triple
            or suffix != (".exe" if current.startswith("win32-") else "")
            or tool(["git", "rev-parse", "HEAD"]) != revision
            or "host: " + triple not in tool(["rustc", "-vV"]).splitlines()):
        raise ValueError("native compiler, host and source revision required")


if __name__ == "__main__":
    validate((ROOT / ".github/workflows/rust-launcher.yml").read_text(), *sys.argv[1:])
