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


def read_native_locator(root):
    """Read the generated locator while the verified gateway is alive."""
    instance = _read_custody_json(Path(root) / ".service-lasso/native-instance.json")
    _validate_locator(instance)
    return instance


def _read_custody_json(path):
    import json
    # The generated workspace and its state directory are held without delete
    # sharing during the read. The final file is opened without following a
    # reparse point, and its held identity is compared to its named identity.
    path = Path(path)
    held = []
    if os.name == "nt":
        import ctypes
        import msvcrt
        from ctypes import wintypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                      wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
        kernel.CreateFileW.restype = wintypes.HANDLE
        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        class Info(ctypes.Structure):
            _fields_ = [("attributes", wintypes.DWORD), ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME),
                        ("written", wintypes.FILETIME), ("volume", wintypes.DWORD), ("sizeHigh", wintypes.DWORD),
                        ("sizeLow", wintypes.DWORD), ("links", wintypes.DWORD), ("indexHigh", wintypes.DWORD),
                        ("indexLow", wintypes.DWORD)]
        kernel.GetFileInformationByHandle.argtypes = [wintypes.HANDLE, ctypes.POINTER(Info)]
        def identity(handle, directory):
            info = Info()
            if (not kernel.GetFileInformationByHandle(handle, ctypes.byref(info)) or info.attributes & 0x400
                    or bool(info.attributes & 0x10) != directory):
                raise ValueError("prior command custody")
            return (info.volume, info.indexHigh, info.indexLow, info.attributes)
        try:
            for item in (path.parent.parent, path.parent):
                before = item.lstat()
                if not stat.S_ISDIR(before.st_mode) or getattr(before, "st_file_attributes", 0) & 0x400:
                    raise ValueError("prior command custody")
                handle = kernel.CreateFileW(str(item), 0x80, 3, None, 3, 0x02200000, None)
                if not handle or handle == ctypes.c_void_p(-1).value:
                    raise ValueError("prior command custody")
                held.append(handle)
                if identity(handle, True) != security(item)[0]:
                    raise ValueError("prior command custody")
                after = item.lstat()
                if (before.st_dev, before.st_ino, before.st_mode) != (after.st_dev, after.st_ino, after.st_mode):
                    raise ValueError("prior command custody")
            before = path.lstat()
            if (not stat.S_ISREG(before.st_mode) or stat.S_ISLNK(before.st_mode)
                    or getattr(before, "st_file_attributes", 0) & 0x400 or not 0 < before.st_size <= 65536):
                raise ValueError("prior command custody")
            handle = kernel.CreateFileW(str(path), 0x80000080, 3, None, 3, 0x00200000, None)
            if not handle or handle == ctypes.c_void_p(-1).value:
                raise ValueError("prior command custody")
            try:
                if identity(handle, False) != security(path)[0]:
                    raise ValueError("prior command custody")
                fd = msvcrt.open_osfhandle(handle, os.O_RDONLY | os.O_BINARY)
            except BaseException:
                kernel.CloseHandle(handle)
                raise
            with os.fdopen(fd, "rb") as stream:
                opened = os.fstat(stream.fileno())
                raw = stream.read(65537)
                finished = os.fstat(stream.fileno())
                after = path.lstat()
            expected = (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
            if (not before.st_ino or len(raw) != before.st_size
                    or any((v.st_dev, v.st_ino, v.st_size, v.st_mtime_ns) != expected
                           or getattr(v, "st_file_attributes", 0) & 0x400 for v in (opened, finished, after))):
                raise ValueError("prior command custody")
        finally:
            for handle in reversed(held):
                if not kernel.CloseHandle(handle):
                    raise ValueError("prior command custody")
    else:
        before = path.lstat()
        if not stat.S_ISREG(before.st_mode) or not 0 < before.st_size <= 65536:
            raise ValueError("prior command custody")
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
        with os.fdopen(fd, "rb") as stream:
            opened = os.fstat(stream.fileno()); raw = stream.read(65537); finished = os.fstat(stream.fileno())
        after = path.lstat()
        expected = (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
        if len(raw) != before.st_size or any((v.st_dev, v.st_ino, v.st_size, v.st_mtime_ns) != expected
                                             for v in (opened, finished, after)):
            raise ValueError("prior command custody")
    def unique(pairs):
        row = dict(pairs)
        if len(row) != len(pairs):
            raise ValueError("prior command custody")
        return row
    return json.loads(raw, object_pairs_hook=unique, parse_constant=lambda _: (_ for _ in ()).throw(ValueError("prior command custody")))


def _validate_locator(instance):
    import re
    if (type(instance) is not dict or set(instance) != {"schemaVersion", "workspaceId", "servicesId", "instanceId", "api"}
            or type(instance["schemaVersion"]) is not int or instance["schemaVersion"] != 1
            or type(instance["workspaceId"]) is not str or not re.fullmatch(r"[0-9a-f]{64}", instance["workspaceId"])
            or type(instance["servicesId"]) is not str or not re.fullmatch(r"[0-9a-f]{64}", instance["servicesId"])
            or type(instance["instanceId"]) is not str or not re.fullmatch(r"native-owner-[0-9a-f]{32}", instance["instanceId"])
            or type(instance["api"]) is not str or not re.fullmatch(r"http://127\.0\.0\.1:[1-9][0-9]{0,4}", instance["api"])):
        raise ValueError("prior command custody")


def prior_command_custody(root, gateway_pid, observed_locator):
    """Bind custody to the held old gateway and locator observed while it lived."""
    import re
    root = Path(root)
    if type(gateway_pid) is not int or gateway_pid <= 1:
        raise ValueError("prior command custody")
    _validate_locator(observed_locator)
    directory = root / ".service-lasso"
    recovery = directory / "workspace-command.lock.recovery"
    try:
        recovery.lstat()
    except FileNotFoundError:
        pass
    else:
        raise ValueError("prior command custody")
    record = _read_custody_json(directory / "workspace-command.lock")
    try:
        current = read_native_locator(root)
    except FileNotFoundError:
        current = None
    if current is not None and current != observed_locator:
        raise ValueError("prior command custody")
    if (type(record) is not dict or set(record) != {"pid", "nonce", "createdAt", "nativeCustody", "workspaceId"}
            or type(record["pid"]) is not int or record["pid"] != gateway_pid
            or type(record["nonce"]) is not str or not re.fullmatch(r"[0-9a-f]{32}", record["nonce"])
            or record["createdAt"] != "1970-01-01T00:00:00.000Z"
            or record["nativeCustody"] != "service-lasso.native-command.owner.v1"
            or record["workspaceId"] != observed_locator["workspaceId"]):
        raise ValueError("prior command custody")
    return "retired" if current is None else "retained"
