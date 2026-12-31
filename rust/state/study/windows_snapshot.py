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
        handle = kernel.CreateFileW(str(path), access, 1, None, 3, flags, None)
        if not handle or handle == INVALID: raise ValueError("fixture handle unavailable")
        handles.append(handle)
        row = Info()
        if not kernel.GetFileInformationByHandle(handle, ctypes.byref(row)):
            raise ValueError("fixture handle identity")
        if row.attributes & 0x400 or bool(row.attributes & 0x10) != directory or (not directory and row.links != 1):
            raise ValueError("fixture handle type")
        return handle, row
    def identity(row):
        return (row.volume, row.index_high, row.index_low, row.attributes, row.links, row.size_high, row.size_low)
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
    def visit(path, rel):
        directory, row = open_held(path, True)
        result[rel] = ("directory", identity(row), descriptor(directory), None)
        with os.scandir(path) as scan:
            entries = sorted((entry.name for entry in scan))
        if len(result) + len(entries) > 10000: raise ValueError("fixture namespace size")
        for name in entries:
            item = path / name
            before = item.lstat()
            if stat.S_ISLNK(before.st_mode) or getattr(before, "st_file_attributes", 0) & 0x400:
                raise ValueError("fixture link")
            child_rel = name if rel == "." else rel + "/" + name
            if stat.S_ISDIR(before.st_mode):
                visit(item, child_rel)
            elif stat.S_ISREG(before.st_mode):
                handle, row = open_held(item, False)
                size = (row.size_high << 32) | row.size_low
                if size != before.st_size: raise ValueError("fixture file changed")
                result[child_rel] = ("file", identity(row), descriptor(handle), content(handle, size))
                after = Info()
                if not kernel.GetFileInformationByHandle(handle, ctypes.byref(after)) or identity(after) != identity(row):
                    raise ValueError("fixture file changed")
            else:
                raise ValueError("fixture member type")
            after = item.lstat()
            if (before.st_dev, before.st_ino, before.st_mode, before.st_size) != (after.st_dev, after.st_ino, after.st_mode, after.st_size):
                raise ValueError("fixture member changed")
        with os.scandir(path) as scan:
            if sorted(entry.name for entry in scan) != entries: raise ValueError("fixture namespace changed")
        after = Info()
        if not kernel.GetFileInformationByHandle(directory, ctypes.byref(after)) or identity(after) != identity(row):
            raise ValueError("fixture directory changed")
    try:
        visit(root, ".")
        return result
    finally:
        failed = False
        for handle in reversed(handles):
            if not kernel.CloseHandle(handle): failed = True
        if failed: raise ValueError("fixture handle close")
