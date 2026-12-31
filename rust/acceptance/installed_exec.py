"""Bounded, child-only Linux exec observer for generated acceptance processes.

The caller owns the command, environment, directory and independent image pins.
This module deliberately does not attach to PIDs or retain command/output data.
"""
import ctypes
import errno
import platform
import hashlib
import os
import signal
import sys
import time

_LIBC = ctypes.CDLL(None, use_errno=True)
_LIBC.ptrace.argtypes = (ctypes.c_ulong, ctypes.c_ulong, ctypes.c_void_p, ctypes.c_void_p)
_LIBC.ptrace.restype = ctypes.c_long
_PTRACE_TRACEME, _PTRACE_CONT, _PTRACE_SETOPTIONS, _PTRACE_GETEVENTMSG = 0, 7, 0x4200, 0x4201
_OPTIONS = 0x2 | 0x4 | 0x8 | 0x10 | 0x00100000  # fork, vfork, clone, exec, exitkill
_EXEC = 4
_FORK_EVENTS = {1, 2, 3}
_WALL = 0x40000000


class _Filter(ctypes.Structure):
    _fields_ = [("code", ctypes.c_ushort), ("jt", ctypes.c_ubyte),
                ("jf", ctypes.c_ubyte), ("k", ctypes.c_uint32)]


class _Program(ctypes.Structure):
    _fields_ = [("length", ctypes.c_ushort), ("filters", ctypes.POINTER(_Filter))]


def _restrict_untraced_clones():
    # Seccomp is inherited by descendants. clone3's pointed-to flags cannot be
    # inspected by classic BPF, so return ENOSYS for libc's clone fallback.
    arch = {"x86_64": (0xc000003e, 56), "aarch64": (0xc00000b7, 220)}.get(platform.machine())
    if arch is None:
        raise OSError("unsupported architecture")
    audit_arch, clone = arch
    rules = [
        (0x20, 0, 0, 4), (0x15, 1, 0, audit_arch), (0x06, 0, 0, 0x80000000),
        (0x20, 0, 0, 0), (0x45, 0, 1, 0x40000000), (0x06, 0, 0, 0x80000000),
        (0x15, 0, 1, 435), (0x06, 0, 0, 0x00050000 | errno.ENOSYS),
        (0x15, 0, 3, clone), (0x20, 0, 0, 16), (0x45, 0, 1, 0x00800000),
        (0x06, 0, 0, 0x00050000 | errno.EPERM), (0x06, 0, 0, 0x7fff0000),
    ]
    filters = (_Filter * len(rules))(*(_Filter(*row) for row in rules))
    program = _Program(len(rules), filters)
    if (_LIBC.prctl(38, 1, 0, 0, 0) != 0 or
            _LIBC.prctl(22, 2, ctypes.byref(program), 0, 0) != 0):
        raise OSError(ctypes.get_errno(), "seccomp unavailable")


def _ptrace(request, pid=0, data=0):
    ctypes.set_errno(0)
    result = _LIBC.ptrace(request, pid, None, data)
    if result == -1 and ctypes.get_errno():
        raise OSError(ctypes.get_errno(), "ptrace failed")
    return result


def _wait_owned(tasks):
    for tid in tuple(tasks):
        try:
            waited, status = os.waitpid(tid, os.WNOHANG | _WALL)
        except ChildProcessError:
            continue
        if waited:
            return waited, status
    return 0, 0


def _digest(pid):
    digest = hashlib.sha256()
    with open(f"/proc/{pid}/exe", "rb") as image:
        for block in iter(lambda: image.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def observe(command, *, cwd, env, pins, required, timeout=10):
    """Return sanitized evidence; pins maps independent SHA-256 to role string.

    Run from a single-threaded controller. Product and fixture roles must be
    explicitly named; required is a nonempty set of product digests. The
    process is traced from birth, never by attaching to a pre-existing PID.
    """
    result = {"status": "failed", "reason": "invalid-input", "images": []}
    if (not sys.platform.startswith("linux") or not command or not 0 < timeout <= 300
            or not pins or not required or not set(required) <= set(pins)
            or any(len(k) != 64 or any(c not in "0123456789abcdef" for c in k)
                   or v not in ("product", "fixture") for k, v in pins.items())
            or any(pins[k] != "product" for k in required)):
        return result
    try:
        pid = os.fork()
    except OSError:
        result["reason"] = "tracing-unavailable-or-incomplete"
        return result
    if pid == 0:
        try:
            os.setsid()
            null = os.open(os.devnull, os.O_RDWR)
            for fd in (0, 1, 2):
                os.dup2(null, fd)
            if null > 2:
                os.close(null)
            os.chdir(cwd)
            _restrict_untraced_clones()
            _ptrace(_PTRACE_TRACEME)
            os.kill(os.getpid(), signal.SIGSTOP)
            os.execve(command[0], command, env)
        except BaseException:
            os._exit(127)
    tasks = {pid}
    newborn = set()
    counts = {}
    reason = None
    deadline = time.monotonic() + timeout
    root_exit = None
    initialized = False
    try:
        while tasks:
            if time.monotonic() >= deadline:
                reason = "timeout"
                break
            try:
                tid, status = _wait_owned(tasks)
            except ChildProcessError:
                reason = "incomplete-capture"
                break
            if not tid:
                time.sleep(0.005)
                continue
            if tid not in tasks:
                reason = "unexpected-tracee"
                break
            if os.WIFEXITED(status) or os.WIFSIGNALED(status):
                tasks.remove(tid)
                newborn.discard(tid)
                if os.WIFSIGNALED(status) and os.WTERMSIG(status) == signal.SIGSYS:
                    reason = "unsupported-syscall-architecture"
                    break
                if tid == pid:
                    root_exit = os.waitstatus_to_exitcode(status)
                continue
            if not os.WIFSTOPPED(status):
                reason = "incomplete-capture"
                break
            sig = os.WSTOPSIG(status)
            event = status >> 16
            if tid == pid and sig == signal.SIGSTOP and not initialized:
                _ptrace(_PTRACE_SETOPTIONS, tid, _OPTIONS)
                initialized = True
            elif event in _FORK_EVENTS:
                child = ctypes.c_ulong()
                _ptrace(_PTRACE_GETEVENTMSG, tid, ctypes.addressof(child))
                tasks.add(child.value)
                newborn.add(child.value)
            elif sig == signal.SIGSTOP and tid in newborn and not event:
                newborn.discard(tid)
            elif event == _EXEC:
                previous = ctypes.c_ulong()
                _ptrace(_PTRACE_GETEVENTMSG, tid, ctypes.addressof(previous))
                if previous.value != tid:
                    reason = "unsupported-thread-exec"
                    break
                identity = _digest(tid)
                if identity not in pins:
                    reason = "unknown-image"
                    break
                counts[identity] = counts.get(identity, 0) + 1
            elif sig in (signal.SIGSTOP, signal.SIGTRAP):
                reason = "unsupported-trace-stop"
                break
            deliver = 0 if sig in (signal.SIGSTOP, signal.SIGTRAP) else sig
            _ptrace(_PTRACE_CONT, tid, deliver)
        if reason is None:
            if not initialized:
                reason = "tracing-unavailable-or-incomplete"
            elif root_exit != 0:
                reason = "root-failed"
            elif not set(required) <= counts.keys():
                reason = "missing-required-image"
            else:
                result["status"] = "passed"
                reason = "complete"
    except (OSError, ValueError):
        reason = "tracing-unavailable-or-incomplete"
    finally:
        if tasks:
            for tid in tuple(tasks):
                try:
                    os.kill(tid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            end = time.monotonic() + 2
            while tasks and time.monotonic() < end:
                try:
                    tid, status = _wait_owned(tasks)
                    if tid and (os.WIFEXITED(status) or os.WIFSIGNALED(status)):
                        tasks.discard(tid)
                    elif tid and os.WIFSTOPPED(status):
                        try:
                            _ptrace(_PTRACE_CONT, tid, signal.SIGKILL)
                        except OSError:
                            pass
                    else:
                        time.sleep(0.005)
                except ChildProcessError:
                    break
            if tasks:
                reason = "teardown-incomplete"
                result["status"] = "failed"
    result["reason"] = reason
    result["images"] = [{"sha256": key, "role": pins[key], "count": counts[key]}
                        for key in sorted(counts)]
    return result
