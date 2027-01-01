"""Generated reader test Job; adapted from #2740 owned-test Job custody.

Never invokes a reader itself. Exact source and native controls require review.
"""
import ctypes
from ctypes import wintypes
import os
import subprocess
import time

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
set_job = signature("SetInformationJobObject", wintypes.BOOL, HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD)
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


class BasicLimits(ctypes.Structure):
    _fields_ = [("process_time", ctypes.c_int64), ("job_time", ctypes.c_int64),
                ("flags", wintypes.DWORD), ("minimum_working_set", ctypes.c_size_t),
                ("maximum_working_set", ctypes.c_size_t), ("active_limit", wintypes.DWORD),
                ("affinity", ctypes.c_size_t), ("priority", wintypes.DWORD),
                ("scheduling", wintypes.DWORD)]


class IoCounters(ctypes.Structure):
    _fields_ = [(name, ctypes.c_uint64) for name in
                ("read_operations", "write_operations", "other_operations", "read_bytes", "write_bytes", "other_bytes")]


class ExtendedLimits(ctypes.Structure):
    _fields_ = [("basic", BasicLimits), ("io", IoCounters),
                ("process_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t),
                ("peak_process_memory", ctypes.c_size_t), ("peak_job_memory", ctypes.c_size_t)]


class Accounting(ctypes.Structure):
    _fields_ = [("user", ctypes.c_int64), ("kernel", ctypes.c_int64), ("period_user", ctypes.c_int64),
                ("period_kernel", ctypes.c_int64), ("faults", wintypes.DWORD), ("total", wintypes.DWORD),
                ("active", wintypes.DWORD), ("terminated", wintypes.DWORD)]


def failure():
    raise ctypes.WinError(ctypes.get_last_error())


def remaining(deadline):
    value = deadline - time.monotonic()
    if value <= 0:
        raise ValueError("owned Job deadline expired")
    return value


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
        if not callable(before_resume):
            raise ValueError("held image binding required")
        self.handle = create(None, None)
        self.process = None
        self.bound = None
        self.observer = None
        assigned = False
        if not self.handle:
            failure()
        try:
            limits = ExtendedLimits()
            limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            if not set_job(self.handle, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
                failure()
            confirmed = ExtendedLimits()
            if (not query(self.handle, 9, ctypes.byref(confirmed), ctypes.sizeof(confirmed), None)
                    or not confirmed.basic.flags & 0x2000):
                raise ValueError("job close policy unavailable")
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
                self.bound = before_resume(self.process.pid)
                if self.bound is None or self.process.poll() is not None:
                    raise ValueError("suspended owner binding")
                if resume(thread) != 1:
                    raise ValueError("unexpected suspend count")
            finally:
                if not close(thread):
                    failure()
        except BaseException:
            # The job and suspended process were created exclusively by this
            # controller. Preserve failure even if cleanup succeeds.
            try:
                if self.process is not None:
                    deadline = time.monotonic() + 10
                    if assigned:
                        if not terminate(self.handle, 1):
                            self.process.kill()
                    else:
                        self.process.kill()
                    self.process.wait(timeout=remaining(deadline))
                    if assigned:
                        # A resumed process may have descendants even when
                        # construction fails. Verify the entire Job drained
                        # before closing it; failure remains unavailable.
                        self.wait_empty_until([self.bound] if self.bound is not None else [], deadline)
            finally:
                try:
                    if self.bound is not None:
                        self.bound.close()
                        self.bound = None
                finally:
                    try:
                        if self.observer is not None:
                            self.observer.close()
                            self.observer = None
                    finally:
                        close(self.handle)
                        self.handle = None
            raise

    def active(self):
        row = Accounting()
        if not query(self.handle, 1, ctypes.byref(row), ctypes.sizeof(row), None):
            failure()
        return row.active

    def wait_empty(self, handles, timeout):
        return self.wait_empty_until(handles, time.monotonic() + timeout)

    def wait_empty_until(self, handles, deadline):
        while time.monotonic() < deadline:
            if self.active() == 0 and all(handle.exited(0) for handle in handles):
                remaining(deadline)  # Slow final observations cannot extend the budget.
                return
            time.sleep(min(.02, remaining(deadline)))
        raise ValueError("owned job did not become empty")

    def abort(self, handles, timeout=15):
        # The unnamed job received only this suspended, controller-created
        # root and its descendants. Forced cleanup never counts as a pass.
        deadline = time.monotonic() + timeout
        if self.active() and not terminate(self.handle, 1):
            failure()
        self.process.wait(timeout=remaining(deadline))
        self.wait_empty_until(handles, deadline)
        self.close()
        remaining(deadline)

    def close(self):
        if self.active() != 0:
            raise ValueError("cannot close a live owned job as clean")
        if not close(self.handle):
            failure()
        self.handle = None
