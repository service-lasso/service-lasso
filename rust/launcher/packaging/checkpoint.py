"""Observe generated lifecycle checkpoints without releasing any owner locks."""
import hashlib
import os
import stat


def require_contention(path):
    import ctypes
    import msvcrt
    from ctypes import wintypes

    lock = ctypes.WinDLL("kernel32", use_last_error=True).LockFile
    lock.argtypes = [wintypes.HANDLE] + [wintypes.DWORD] * 4
    lock.restype = wintypes.BOOL
    with path.open("rb", buffering=0) as stream:
        # Closing this handle also releases an unexpectedly acquired lock.
        if lock(msvcrt.get_osfhandle(stream.fileno()), 0, 0, 1, 0):
            raise AssertionError("expected active owner lock")
        if ctypes.get_last_error() != 33:  # ERROR_LOCK_VIOLATION
            raise ctypes.WinError(ctypes.get_last_error())


def checkpoint(workspace, *, live=False, demo=False):
    locked = {}
    if live and os.name == "nt":
        state = workspace / ".service-lasso/native-state"
        locked = {state / "lease": 0, state / "workflows/owner.lock": 0}
        if demo:
            locked[state / "services/run/demo/custody.lock"] = len(b"active-custody-v1\n")
    return snapshot(workspace, locked, require_contention)


def snapshot(workspace, locked, check_lock):
    result = {}
    for path in workspace.rglob("*"):
        info = path.lstat()
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise AssertionError("redirected checkpoint")
        if stat.S_ISDIR(info.st_mode):
            continue
        if not stat.S_ISREG(info.st_mode):
            raise AssertionError("unexpected checkpoint entry")
        name = path.relative_to(workspace).as_posix()
        if path in locked:
            if info.st_nlink != 1 or not info.st_ino or info.st_size != locked[path]:
                raise AssertionError("unexpected lock identity or length")
            check_lock(path)
            result[name] = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
        else:
            result[name] = hashlib.sha256(path.read_bytes()).hexdigest()
    if any(path.relative_to(workspace).as_posix() not in result for path in locked):
        raise AssertionError("missing owner lock")
    return result
