"""Closed process context comparisons for the proposed SI-10 fixture."""
import os
from pathlib import Path
from network import _safe_exec_boundary


def _id(path):
    info = os.stat(path)
    return info.st_dev, info.st_ino


def _effective_uid(pid):
    rows = [line for line in Path(f'/proc/{pid}/status').read_text().splitlines()
            if line.startswith('Uid:')]
    if len(rows) != 1:
        raise ValueError('uid_unavailable')
    values = rows[0].split()[1:]
    if len(values) != 4 or not all(value.isdecimal() for value in values):
        raise ValueError('uid_unavailable')
    return int(values[1])


class BoundContext:
    def __init__(self):
        self.uid = os.geteuid()
        self.net = _id('/proc/self/ns/net')
        self.mount = _id('/proc/self/ns/mnt')
        self.root = _id('/proc/self/root')

    def matches(self, pid):
        try:
            return (_effective_uid(pid) == self.uid and
                    _id(f'/proc/{pid}/ns/net') == self.net and
                    _id(f'/proc/{pid}/ns/mnt') == self.mount and
                    _id(f'/proc/{pid}/root') == self.root and
                    _safe_exec_boundary(Path(f'/proc/{pid}/status').read_text().splitlines()))
        except (OSError, ValueError):
            return False
