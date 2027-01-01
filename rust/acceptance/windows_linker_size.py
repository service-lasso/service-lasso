"""Closed metadata-only measurement of a held native linker image."""
import ctypes
import json
import os
import re


def category(size):
    if type(size) is not int or size < 0:
        raise ValueError("size unavailable")
    if size <= 64 * 1024 * 1024: return "at-most-64-mib"
    if size <= 128 * 1024 * 1024: return "over-64-to-128-mib"
    if size <= 256 * 1024 * 1024: return "over-128-to-256-mib"
    return "over-256-mib"


def measure(held):
    if os.name != "nt" or held.directory:
        raise ValueError("size unavailable")
    held.verify()
    size = ctypes.c_longlong()
    held.kernel.GetFileSizeEx.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_longlong)]
    held.kernel.GetFileSizeEx.restype = ctypes.c_int
    if not held.kernel.GetFileSizeEx(held.handle, ctypes.byref(size)):
        raise ValueError("size unavailable")
    result = category(size.value)
    held.verify()
    return result


def write(path, host, source, run, attempt, bucket):
    if (host not in {"win32-x64", "win32-arm64"} or not re.fullmatch(r"[0-9a-f]{40}", source)
            or not re.fullmatch(r"[0-9]+", run) or not re.fullmatch(r"[0-9]+", attempt)
            or bucket not in {"over-64-to-128-mib", "over-128-to-256-mib", "over-256-mib"}):
        raise ValueError("size receipt unavailable")
    row = dict(qualified=False, scope="held-linker-size-category", host=host,
               testSourceRevision=source, runId=run, runAttempt=attempt,
               admission="over-limit", sizeCategory=bucket)
    with path.open("x", encoding="utf-8") as stream:
        json.dump(row, stream, sort_keys=True)
        stream.write("\n")
