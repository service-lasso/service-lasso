"""Held, path-redacted snapshots of one generated Windows fixture tree."""
import ctypes
from ctypes import wintypes
import hashlib
import os
from pathlib import Path
import stat

if os.name != "nt":
    raise RuntimeError("Windows host required")

kernel = ctypes.WinDLL("kernel32", use_last_error=True)
security_api = ctypes.WinDLL("advapi32", use_last_error=True)
HANDLE = wintypes.HANDLE
INVALID = ctypes.c_void_p(-1).value
kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, HANDLE]
kernel.CreateFileW.restype = HANDLE
kernel.CloseHandle.argtypes = [HANDLE]
kernel.GetFileInformationByHandle.argtypes = [HANDLE, ctypes.c_void_p]
kernel.ReadFile.argtypes = [HANDLE, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p]
kernel.LocalFree.argtypes = [ctypes.c_void_p]
kernel.LocalFree.restype = ctypes.c_void_p
security_api.GetSecurityInfo.argtypes = [HANDLE, ctypes.c_int, wintypes.DWORD, ctypes.POINTER(ctypes.c_void_p), ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p), ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
security_api.GetSecurityDescriptorLength.argtypes = [ctypes.c_void_p]
security_api.GetSecurityDescriptorLength.restype = wintypes.DWORD

class Info(ctypes.Structure):
    _fields_ = [("attributes", wintypes.DWORD), ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME),
                ("written", wintypes.FILETIME), ("volume", wintypes.DWORD), ("size_high", wintypes.DWORD),
                ("size_low", wintypes.DWORD), ("links", wintypes.DWORD), ("index_high", wintypes.DWORD),
                ("index_low", wintypes.DWORD)]


def _native_named_identity(path, directory):
    # Compare like with like: CPython may expose FileIdInfo identities while
    # GetFileInformationByHandle exposes legacy volume/index fields.
    flags = 0x00200000 | (0x02000000 if directory else 0)
    handle = kernel.CreateFileW(str(path), 0x00000080, 7, None, 3, flags, None)
    if not handle or handle == INVALID:
        raise ValueError("fixture named identity")
    try:
        row = Info()
        if (not kernel.GetFileInformationByHandle(handle, ctypes.byref(row))
                or row.attributes & 0x400 or bool(row.attributes & 0x10) != directory
                or (not directory and row.links != 1)):
            raise ValueError("fixture named identity")
        index = (row.index_high << 32) | row.index_low
        if not index:
            raise ValueError("fixture named identity")
        return row.volume, index
    finally:
        if not kernel.CloseHandle(handle):
            raise ValueError("fixture handle close")


def _same_python_identity(before, after):
    return (before.st_ino and after.st_ino and
            (before.st_dev, before.st_ino) == (after.st_dev, after.st_ino) and
            not getattr(before, "st_file_attributes", 0) & 0x400 and
            not getattr(after, "st_file_attributes", 0) & 0x400)


def snapshot(root):
    root = Path(root)
    if not root.is_absolute(): raise ValueError("fixture root")
    handles = []
    result = {}
    def open_held(path, directory):
        # OPEN_REPARSE_POINT; omit delete/write sharing to prevent replacement
        # or modification while the snapshot holds this object.
        access = 0x00020081 if directory else 0x80020080
        flags = 0x00200000 | (0x02000000 if directory else 0)
        handle = kernel.CreateFileW(str(path), access, 3 if directory else 1, None, 3, flags, None)
        if not handle or handle == INVALID: raise ValueError("fixture handle unavailable")
        handles.append(handle)
        row = Info()
        if not kernel.GetFileInformationByHandle(handle, ctypes.byref(row)):
            raise ValueError("fixture handle identity")
        if row.attributes & 0x400 or bool(row.attributes & 0x10) != directory or (not directory and row.links != 1):
            raise ValueError("fixture handle type")
        return handle, row
    def identity(row):
        return (row.volume, row.index_high, row.index_low, row.attributes, row.links, row.size_high, row.size_low,
                row.written.dwHighDateTime, row.written.dwLowDateTime)
    def matches_info(path, named, row, directory):
        # Python identities compare only with Python identities; held and
        # freshly named Windows handles compare only with the same Win32 API.
        if not _same_python_identity(named, path.lstat()):
            raise ValueError("fixture named identity")
        expected = (row.volume, (row.index_high << 32) | row.index_low)
        if not expected[1] or _native_named_identity(path, directory) != expected:
            raise ValueError("fixture named identity")
    def matches_named(path, row, directory):
        matches_info(path, path.lstat(), row, directory)
    def descriptor(handle):
        owner, dacl, sd = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
        try:
            if security_api.GetSecurityInfo(handle, 1, 5, ctypes.byref(owner), None, ctypes.byref(dacl), None, ctypes.byref(sd)) != 0 or not owner.value or not sd.value:
                raise ValueError("fixture security unavailable")
            length = security_api.GetSecurityDescriptorLength(sd)
            if not 0 < length <= 65536: raise ValueError("fixture security size")
            return hashlib.sha256(ctypes.string_at(sd, length)).hexdigest()
        finally:
            if sd.value and kernel.LocalFree(sd): raise ValueError("fixture security release")
    def content(handle, size):
        if size > 16 * 1024 * 1024: raise ValueError("fixture file size")
        digest, total = hashlib.sha256(), 0
        buffer = ctypes.create_string_buffer(65536)
        while total < size:
            received = wintypes.DWORD()
            if not kernel.ReadFile(handle, buffer, min(len(buffer), size-total), ctypes.byref(received), None) or received.value == 0:
                raise ValueError("fixture file read")
            total += received.value
            digest.update(buffer.raw[:received.value])
        return digest.hexdigest()
    def visit(path, rel, expected):
        directory, directory_row = open_held(path, True)
        matches_info(path, expected, directory_row, True)
        matches_named(path, directory_row, True)
        security_before = descriptor(directory)
        result[rel] = ("directory", identity(directory_row), security_before, None)
        with os.scandir(path) as scan:
            entries = sorted((entry.name, Path(entry.path).lstat()) for entry in scan)
        if len(result) + len(entries) > 10000: raise ValueError("fixture namespace size")
        for name, before in entries:
            item = path / name
            if stat.S_ISLNK(before.st_mode) or getattr(before, "st_file_attributes", 0) & 0x400:
                raise ValueError("fixture link")
            child_rel = name if rel == "." else rel + "/" + name
            if stat.S_ISDIR(before.st_mode):
                visit(item, child_rel, before)
            elif stat.S_ISREG(before.st_mode):
                handle, row = open_held(item, False)
                matches_info(item, before, row, False)
                matches_named(item, row, False)
                size = (row.size_high << 32) | row.size_low
                if size != before.st_size: raise ValueError("fixture file changed")
                file_security = descriptor(handle)
                digest = content(handle, size)
                after = Info()
                if (not kernel.GetFileInformationByHandle(handle, ctypes.byref(after))
                        or identity(after) != identity(row) or descriptor(handle) != file_security):
                    raise ValueError("fixture file changed")
                matches_named(item, after, False)
                result[child_rel] = ("file", identity(after), file_security, digest)
            else:
                raise ValueError("fixture member type")
            after = item.lstat()
            if (before.st_dev, before.st_ino, before.st_mode, before.st_size) != (after.st_dev, after.st_ino, after.st_mode, after.st_size):
                raise ValueError("fixture member changed")
        with os.scandir(path) as scan:
            if sorted(entry.name for entry in scan) != [name for name, _ in entries]: raise ValueError("fixture namespace changed")
        after = Info()
        if (not kernel.GetFileInformationByHandle(directory, ctypes.byref(after))
                or identity(after) != identity(directory_row)):
            raise ValueError("fixture directory identity changed")
        if descriptor(directory) != security_before:
            raise ValueError("fixture directory security changed")
        matches_named(path, after, True)
    try:
        # Hold every named ancestor without delete sharing; a final-component
        # no-follow flag alone does not protect intermediate reparse points.
        for ancestor in reversed(root.parents):
            expected = ancestor.lstat()
            handle, info = open_held(ancestor, True)
            matches_info(ancestor, expected, info, True)
            matches_named(ancestor, info, True)
        visit(root, ".", root.lstat())
        return result
    finally:
        failed = False
        for handle in reversed(handles):
            if not kernel.CloseHandle(handle): failed = True
        if failed: raise ValueError("fixture handle close")


class HeldChain:
    """Retain generated root and every ancestor without delete sharing."""
    def __init__(self, root):
        self.root = Path(root)
        self.held = []
        if not self.root.is_absolute(): raise ValueError("fixture root")
        try:
            for path in [*reversed(self.root.parents), self.root]:
                before = path.lstat()
                if not stat.S_ISDIR(before.st_mode) or getattr(before, "st_file_attributes", 0) & 0x400:
                    raise ValueError("fixture chain type")
                # FILE_LIST_DIRECTORY makes the held directory participate in
                # share checks; attribute-only opens do not deny rename.
                handle = kernel.CreateFileW(str(path), 0x00020081, 3, None, 3, 0x02200000, None)
                if not handle or handle == INVALID: raise ValueError("fixture chain unavailable")
                self.held.append((path, handle, self._identity(handle)))
                self._match(path, self.held[-1][2], before)
            self.verify()
        except BaseException:
            self.close()
            raise
    @staticmethod
    def _identity(handle):
        row = Info()
        if not kernel.GetFileInformationByHandle(handle, ctypes.byref(row)) or row.attributes & 0x400 or not row.attributes & 0x10:
            raise ValueError("fixture chain identity")
        return (row.volume, (row.index_high << 32) | row.index_low)
    @staticmethod
    def _match(path, expected, named=None):
        value = named if named is not None else path.lstat()
        if (not stat.S_ISDIR(value.st_mode) or
                not _same_python_identity(value, path.lstat()) or
                _native_named_identity(path, True) != expected):
            raise ValueError("fixture chain changed")
    def verify(self):
        for path, handle, expected in self.held:
            if self._identity(handle) != expected: raise ValueError("fixture chain changed")
            self._match(path, expected)
    def close(self):
        failed = False
        for _, handle, _ in reversed(self.held):
            if not kernel.CloseHandle(handle): failed = True
        self.held.clear()
        if failed: raise ValueError("fixture handle close")
    def __enter__(self): return self
    def __exit__(self, *_):
        try: self.verify()
        finally: self.close()
