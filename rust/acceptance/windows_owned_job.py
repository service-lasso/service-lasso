"""Suspended-start Windows Job custody for generated installed-test trees."""
import ctypes
from ctypes import wintypes
import os
import subprocess
import time

from windows_job_deadline import drain, remaining

if os.name != "nt":
    raise RuntimeError("Windows native custody required")

kernel = ctypes.WinDLL("kernel32", use_last_error=True)
HANDLE = wintypes.HANDLE
INVALID = ctypes.c_void_p(-1).value


def signature(name, result, *args):
    fn = getattr(kernel, name)
    fn.restype, fn.argtypes = result, args
    return fn


create = signature("CreateJobObjectW", HANDLE, ctypes.c_void_p, wintypes.LPCWSTR)
assign = signature("AssignProcessToJobObject", wintypes.BOOL, HANDLE, HANDLE)
in_job = signature("IsProcessInJob", wintypes.BOOL, HANDLE, HANDLE, ctypes.POINTER(wintypes.BOOL))
query = signature("QueryInformationJobObject", wintypes.BOOL, HANDLE, ctypes.c_int, ctypes.c_void_p,
                  wintypes.DWORD, ctypes.POINTER(wintypes.DWORD))
terminate = signature("TerminateJobObject", wintypes.BOOL, HANDLE, wintypes.UINT)
close = signature("CloseHandle", wintypes.BOOL, HANDLE)
snapshot = signature("CreateToolhelp32Snapshot", HANDLE, wintypes.DWORD, wintypes.DWORD)
open_thread = signature("OpenThread", HANDLE, wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
thread_pid = signature("GetProcessIdOfThread", wintypes.DWORD, HANDLE)
resume = signature("ResumeThread", wintypes.DWORD, HANDLE)


class ThreadEntry(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("tid", wintypes.DWORD),
                ("pid", wintypes.DWORD), ("priority", wintypes.LONG), ("delta", wintypes.LONG),
                ("flags", wintypes.DWORD)]


first_thread = signature("Thread32First", wintypes.BOOL, HANDLE, ctypes.POINTER(ThreadEntry))
next_thread = signature("Thread32Next", wintypes.BOOL, HANDLE, ctypes.POINTER(ThreadEntry))


class Accounting(ctypes.Structure):
    _fields_ = [("user", ctypes.c_int64), ("kernel", ctypes.c_int64), ("period_user", ctypes.c_int64),
                ("period_kernel", ctypes.c_int64), ("faults", wintypes.DWORD), ("total", wintypes.DWORD),
                ("active", wintypes.DWORD), ("terminated", wintypes.DWORD)]


def failure():
    raise ctypes.WinError(ctypes.get_last_error())


def sole_thread(pid):
    snap = snapshot(4, 0)  # TH32CS_SNAPTHREAD
    if snap == INVALID:
        failure()
    try:
        item = ThreadEntry(); item.size = ctypes.sizeof(item)
        if not first_thread(snap, ctypes.byref(item)):
            failure()
        ids = []
        while True:
            if item.pid == pid:
                ids.append(item.tid)
            if not next_thread(snap, ctypes.byref(item)):
                if ctypes.get_last_error() != 18:
                    failure()
                break
        if len(ids) != 1:
            raise ValueError("suspended owner thread count")
        return ids[0]
    finally:
        if not close(snap):
            failure()


class OwnedJob:
    def __init__(self, argv, *, before_resume=None, before_spawn=None, **kwargs):
        if "creationflags" in kwargs:
            raise ValueError("unexpected process creation flags")
        self.handle = create(None, None)
        self.process = None
        self.bound = None
        self.observer = None
        assigned = False
        if not self.handle:
            failure()
        try:
            if before_spawn is not None:
                self.observer = before_spawn(self)
                if self.observer is None:
                    raise ValueError("job observer unavailable")
            # No instruction from the child runs until the new, unnamed job owns it.
            self.process = subprocess.Popen(argv, creationflags=0x00000004, **kwargs)
            ph = HANDLE(int(self.process._handle))
            if not assign(self.handle, ph):
                failure()
            assigned = True
            member = wintypes.BOOL()
            if not in_job(ph, self.handle, ctypes.byref(member)) or not member.value:
                raise ValueError("owner job membership")
            thread = open_thread(0x0002 | 0x0800, False, sole_thread(self.process.pid))
            if not thread:
                failure()
            try:
                if thread_pid(thread) != self.process.pid or self.process.poll() is not None:
                    raise ValueError("owner thread identity")
                if before_resume is not None:
                    self.bound = before_resume(self.process.pid)
                    if self.bound is None or self.process.poll() is not None:
                        raise ValueError("suspended owner binding")
                if resume(thread) != 1:
                    raise ValueError("unexpected suspend count")
            finally:
                if not close(thread):
                    failure()
        except BaseException as original:
            # Cleanup is failure-only and never converts uncertainty to success.
            # Root and Job waits share one deadline started before termination.
            deadline = time.monotonic() + 10
            cleanup_error = None
            try:
                if self.process is not None:
                    if assigned:
                        if not terminate(self.handle, 1):
                            self.process.kill()
                        drain(self.process, self, [self.bound] if self.bound is not None else [], deadline, clock=time.monotonic)
                    else:
                        self.process.kill()
                        self.process.wait(timeout=remaining(deadline,time.monotonic))
            except BaseException as error:
                cleanup_error = error
            for resource in (self.bound, self.observer):
                if resource is not None:
                    try:
                        resource.close()
                    except BaseException as error:
                        if cleanup_error is None:
                            cleanup_error = error
            self.bound = self.observer = None
            try:
                if not close(self.handle):
                    failure()
            except BaseException as error:
                if cleanup_error is None:
                    cleanup_error = error
            self.handle = None
            if cleanup_error is not None:
                raise original from cleanup_error
            raise

    def active(self):
        row = Accounting()
        if not query(self.handle, 1, ctypes.byref(row), ctypes.sizeof(row), None):
            failure()
        return row.active

    def wait_empty(self, handles, timeout):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.active() == 0 and all(handle.exited(0) for handle in handles):
                if time.monotonic() < deadline:
                    return
                break
            time.sleep(.02)
        raise ValueError("owned job did not become empty")

    def abort(self, handles, timeout=15):
        # The unnamed job received only this suspended, controller-created
        # root and its descendants. Forced cleanup never counts as a pass.
        deadline = time.monotonic() + timeout
        if self.active() and not terminate(self.handle, 1):
            failure()
        drain(self.process, self, handles, deadline, clock=time.monotonic)
        self.close()
        remaining(deadline,time.monotonic)

    def close(self):
        if self.active() != 0:
            raise ValueError("cannot close a live owned job as clean")
        if not close(self.handle):
            failure()
        self.handle = None
