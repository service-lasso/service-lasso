"""Closed classification of terminal framing; never retain terminal contents."""
import re


def framing(data):
    raw = bytes(data)
    pos = 0
    while True:
        pos = raw.find(b"\x1b", pos)
        if pos < 0:
            kind = "none"
            break
        match = re.match(rb"\x1b\[([0-?]*)([ -/]*)([@-~])", raw[pos:])
        if match:
            pos += len(match.group())
            continue
        suffix = raw[pos:pos + 3]
        kind = ("osc" if suffix.startswith(b"\x1b]") else
                "charset" if suffix.startswith((b"\x1b(", b"\x1b)")) else
                "incomplete-csi" if suffix.startswith(b"\x1b[") else "other-escape")
        break
    return dict(firstNonCsi=kind, outputSize="empty" if not raw else "small" if len(raw) < 4096
                else "medium" if len(raw) < 65536 else "large")
