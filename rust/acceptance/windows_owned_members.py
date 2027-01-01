"""Bounded observations only of members of one unnamed, controller-owned Job."""
import ctypes
from ctypes import wintypes
from pathlib import PureWindowsPath

from windows_owned_job import query, in_job
from windows_member_schema import CLASSES
from windows_linker_observation import image_category
from windows_process_handles import open_process, close_handle, image_name, wait, QUERY, SYNCHRONIZE

NAMES = {name + ".exe": name for name in ("cargo", "rustup", "rustc", "link", "cl", "mspdbsrv", "vctip",
                                               "git", "python", "python3", "cmd", "powershell", "conhost")}


class ProcessList(ctypes.Structure):
    _fields_ = [("assigned", wintypes.DWORD), ("count", wintypes.DWORD), ("pids", ctypes.c_size_t * 4096)]


def ids(job):
    row = ProcessList()
    if not query(job.handle, 3, ctypes.byref(row), ctypes.sizeof(row), None):
        raise ValueError("member query unavailable")
    if row.count > len(row.pids) or row.assigned != row.count:
        raise ValueError("member query incomplete")
    values = [int(value) for value in row.pids[:row.count]]
    if any(value <= 1 for value in values) or len(set(values)) != len(values):
        raise ValueError("member query invalid")
    return values


def member(handle, job):
    answer = wintypes.BOOL()
    return bool(in_job(handle, job.handle, ctypes.byref(answer)) and answer.value)


class ImageQueryFailure(ValueError):
    def __init__(self, code):
        super().__init__("member image unavailable")
        self.category = image_category(code)


def image(handle):
    buf = ctypes.create_unicode_buffer(32768); size = wintypes.DWORD(len(buf))
    if not image_name(handle, 0, buf, ctypes.byref(size)):
        raise ImageQueryFailure(ctypes.get_last_error())
    return buf.value


class HeldMember:
    def __init__(self, handle):
        self.handle = handle
    def exited(self, timeout):
        result = wait(self.handle, timeout)
        if result == 0:
            return True
        if result == 0x102:
            return False
        raise ValueError("member wait unavailable")
    def close(self):
        if self.handle is not None:
            handle = self.handle
            if not close_handle(handle):
                raise ValueError("member handle close")
            self.handle = None


def observe(job):
    """Return held handles and a path/PID-free best-effort pre-cleanup projection."""
    held = []
    classes = set()
    state = "complete"
    count = "unavailable"
    try:
        original = ids(job)
        count = "zero" if not original else "one" if len(original) == 1 else "two-to-four" if len(original) <= 4 else "five-plus"
        for pid in original:
            handle = open_process(QUERY | SYNCHRONIZE, False, pid)
            if not handle:
                state = "partial"; classes.add("unknown")
                continue
            item = HeldMember(handle); held.append(item)
            try:
                if item.exited(0) or not member(handle, job):
                    state = "partial"; classes.add("unknown"); continue
                first = image(handle)
                if item.exited(0) or not member(handle, job) or image(handle) != first:
                    state = "partial"; classes.add("unknown"); continue
                classes.add(NAMES.get(PureWindowsPath(first).name.lower(), "other"))
            except Exception:
                state = "partial"; classes.add("unknown")
        if set(ids(job)) != set(original) or len(held) != len(original):
            state = "partial"
        for item in held:
            if item.exited(0) or not member(item.handle, job):
                state = "partial"
    except Exception:
        state = "unavailable"
    return held, dict(state=state, count=count, basenameClasses=sorted(classes))
