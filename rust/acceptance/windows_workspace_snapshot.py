"""Private in-memory snapshot of a generated workspace; no contents leave the runner."""
import hashlib
import os
from pathlib import Path
import stat


def security(path):
    """Observe owner/DACL and physical identity through one non-reparse handle."""
    if os.name != "nt":
        return None
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    api = ctypes.WinDLL("advapi32", use_last_error=True)
    handle = wintypes.HANDLE
    kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                  wintypes.DWORD, wintypes.DWORD, handle]
    kernel.CreateFileW.restype = handle
    kernel.CloseHandle.argtypes = [handle]
    kernel.LocalFree.argtypes = [ctypes.c_void_p]
    kernel.LocalFree.restype = ctypes.c_void_p
    class Info(ctypes.Structure):
        _fields_ = [("attributes", wintypes.DWORD), ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME),
                    ("written", wintypes.FILETIME), ("volume", wintypes.DWORD), ("sizeHigh", wintypes.DWORD),
                    ("sizeLow", wintypes.DWORD), ("links", wintypes.DWORD), ("indexHigh", wintypes.DWORD),
                    ("indexLow", wintypes.DWORD)]
    kernel.GetFileInformationByHandle.argtypes = [handle, ctypes.POINTER(Info)]
    api.GetSecurityInfo.argtypes = [handle, ctypes.c_int, wintypes.DWORD, ctypes.POINTER(ctypes.c_void_p),
                                    ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p), ctypes.c_void_p,
                                    ctypes.POINTER(ctypes.c_void_p)]
    api.GetSecurityDescriptorLength.argtypes = [ctypes.c_void_p]
    api.GetSecurityDescriptorLength.restype = wintypes.DWORD
    opened = kernel.CreateFileW(str(path), 0x20080, 7, None, 3, 0x02200000, None)
    if not opened or opened == ctypes.c_void_p(-1).value:
        raise ValueError("generated workspace security")
    descriptor, owner, dacl = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
    try:
        info = Info()
        if not kernel.GetFileInformationByHandle(opened, ctypes.byref(info)) or info.attributes & 0x400:
            raise ValueError("generated workspace security")
        if api.GetSecurityInfo(opened, 1, 5, ctypes.byref(owner), None, ctypes.byref(dacl), None,
                               ctypes.byref(descriptor)) != 0 or not owner.value or not descriptor.value:
            raise ValueError("generated workspace security")
        size = api.GetSecurityDescriptorLength(descriptor)
        if not 0 < size <= 65536:
            raise ValueError("generated workspace security")
        return ((info.volume, info.indexHigh, info.indexLow, info.attributes),
                hashlib.sha256(ctypes.string_at(descriptor, size)).hexdigest())
    finally:
        released = not descriptor.value or not kernel.LocalFree(descriptor)
        closed = bool(kernel.CloseHandle(opened))
        if not released or not closed:
            raise ValueError("generated workspace security")


def snapshot(root):
    root = Path(root)
    if (not root.is_absolute() or root.is_symlink() or not root.is_dir()
            or getattr(root.lstat(), "st_file_attributes", 0) & 0x400):
        raise ValueError("generated workspace snapshot")
    result, stack = {"": ("directory", security(root))}, [root]
    while stack:
        directory = stack.pop()
        with os.scandir(directory) as scan:
            entries = sorted(scan, key=lambda item: item.name)
        for entry in entries:
            if len(result) >= 10000:
                raise ValueError("generated workspace snapshot")
            path = Path(entry.path)
            # Path.lstat supplies the real Windows file index; DirEntry.stat
            # may report zero identity fields on Windows.
            info = path.lstat()
            if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
                raise ValueError("generated workspace snapshot")
            if os.name == "nt" and not info.st_ino:
                raise ValueError("generated workspace identity")
            identity = (info.st_dev, info.st_ino, info.st_mode, getattr(info, "st_file_attributes", 0))
            relative = path.relative_to(root).as_posix()
            if stat.S_ISDIR(info.st_mode):
                result[relative] = ("directory", identity, security(path))
                stack.append(path)
            elif stat.S_ISREG(info.st_mode) and info.st_size <= 16 * 1024 * 1024:
                with path.open("rb") as stream:
                    opened = os.fstat(stream.fileno())
                    raw = stream.read(16 * 1024 * 1024 + 1)
                    finished = os.fstat(stream.fileno())
                after = path.lstat()
                expected = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns)
                if len(raw) != info.st_size or any((value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns)
                                                   != expected for value in (opened, finished, after)):
                    raise ValueError("generated workspace changed")
                result[relative] = ("file", identity, len(raw), hashlib.sha256(raw).hexdigest(), security(path))
            else:
                raise ValueError("generated workspace snapshot")
    return result
