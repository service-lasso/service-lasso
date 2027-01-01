"""Held Windows process identities for disposable installed-test custody.

Only an observed direct child of a held live parent can be terminated here.
The handle remains held until the caller has observed the actual exit.
"""
import ctypes
from ctypes import wintypes
import hashlib
import os
from pathlib import Path

if os.name != "nt":
    raise RuntimeError("Windows native custody required")

kernel = ctypes.WinDLL("kernel32", use_last_error=True)
HANDLE = wintypes.HANDLE
INVALID = ctypes.c_void_p(-1).value
SYNCHRONIZE = 0x00100000
QUERY = 0x1000
TERMINATE = 1


class Entry(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD),
                ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
                ("parent", wintypes.DWORD), ("priority", wintypes.LONG), ("flags", wintypes.DWORD),
                ("name", wintypes.WCHAR * 260)]


def signature(name, result, *args):
    fn = getattr(kernel, name)
    fn.restype, fn.argtypes = result, args
    return fn


open_process = signature("OpenProcess", HANDLE, wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
close_handle = signature("CloseHandle", wintypes.BOOL, HANDLE)
wait = signature("WaitForSingleObject", wintypes.DWORD, HANDLE, wintypes.DWORD)
image_name = signature("QueryFullProcessImageNameW", wintypes.BOOL, HANDLE, wintypes.DWORD,
                       wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD))
terminate = signature("TerminateProcess", wintypes.BOOL, HANDLE, wintypes.UINT)
snapshot = signature("CreateToolhelp32Snapshot", HANDLE, wintypes.DWORD, wintypes.DWORD)
first = signature("Process32FirstW", wintypes.BOOL, HANDLE, ctypes.POINTER(Entry))
next_entry = signature("Process32NextW", wintypes.BOOL, HANDLE, ctypes.POINTER(Entry))


def failure():
    raise ctypes.WinError(ctypes.get_last_error())


def parents():
    handle = snapshot(2, 0)
    if handle == INVALID:
        failure()
    try:
        entry = Entry()
        entry.size = ctypes.sizeof(entry)
        if not first(handle, ctypes.byref(entry)):
            failure()
        rows = {}
        while True:
            if entry.pid in rows:
                raise ValueError("duplicate process snapshot identity")
            rows[entry.pid] = entry.parent
            if not next_entry(handle, ctypes.byref(entry)):
                if ctypes.get_last_error() != 18:  # ERROR_NO_MORE_FILES
                    failure()
                break
        return rows
    finally:
        if not close_handle(handle):
            failure()


class Held:
    def __init__(self, pid, expected_path, expected_sha256, *, terminate_access=False):
        if type(pid) is not int or pid <= 1:
            raise ValueError("invalid process identity")
        self.pid = pid
        self.expected_path = expected_path
        self.expected_sha256 = expected_sha256
        self.handle = open_process(QUERY | SYNCHRONIZE | (TERMINATE if terminate_access else 0), False, pid)
        self.can_terminate = terminate_access
        if not self.handle:
            failure()
        try:
            self.verify_image(expected_path, expected_sha256)
        except BaseException:
            self.close()
            raise

    def verify_image(self, expected_path, expected_sha256):
        if self.exited(0):
            raise ValueError("process exited before ownership")
        buf = ctypes.create_unicode_buffer(32768)
        size = wintypes.DWORD(len(buf))
        if not image_name(self.handle, 0, buf, ctypes.byref(size)):
            failure()
        path = Path(expected_path)
        if not path.is_absolute() or path.is_symlink() or not os.path.samefile(buf.value, path):
            raise ValueError("process image path")
        with path.open("rb") as stream:
            actual = hashlib.file_digest(stream, "sha256").hexdigest()
        if actual != expected_sha256 or self.exited(0):
            raise ValueError("process image bytes or lifetime")

    def exited(self, timeout_ms):
        result = wait(self.handle, timeout_ms)
        if result == 0:
            return True
        if result == 0x102:
            return False
        failure()

    def stop_child(self, parent):
        if not self.can_terminate or self.exited(0) or parent.exited(0):
            raise ValueError("termination custody")
        parent.verify_image(parent.expected_path, parent.expected_sha256)
        self.verify_image(self.expected_path, self.expected_sha256)
        if parents().get(self.pid) != parent.pid:
            raise ValueError("changed process parent")
        if not terminate(self.handle, 1):
            failure()

    def close(self):
        if self.handle:
            handle, self.handle = self.handle, None
            if not close_handle(handle):
                failure()


def child(parent, pid, expected_path, expected_sha256, *, terminate_access=False):
    if parent.exited(0) or parents().get(pid) != parent.pid:
        raise ValueError("not a live direct child")
    held = Held(pid, expected_path, expected_sha256, terminate_access=terminate_access)
    try:
        if parent.exited(0) or parents().get(pid) != parent.pid:
            raise ValueError("changed child ancestry")
        return held
    except BaseException:
        held.close()
        raise
