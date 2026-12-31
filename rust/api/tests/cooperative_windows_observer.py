"""Fixture-only suspended gateway admission to a non-terminating Windows Job."""
import ctypes
from ctypes import wintypes
import subprocess
import time
import _winapi

class Accounting(ctypes.Structure):
    _fields_ = [(name, ctypes.c_longlong) for name in
                ("user", "kernel", "period_user", "period_kernel")] + [
                    (name, wintypes.DWORD) for name in
                    ("faults", "total", "active", "terminated")]

class Association(ctypes.Structure):
    _fields_ = [("key", ctypes.c_void_p), ("port", wintypes.HANDLE)]

class OwnedJob:
    def __init__(self):
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        k = self.kernel
        k.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
        k.CreateJobObjectW.restype = wintypes.HANDLE
        k.CreateIoCompletionPort.argtypes = [wintypes.HANDLE, wintypes.HANDLE, ctypes.c_size_t, wintypes.DWORD]
        k.CreateIoCompletionPort.restype = wintypes.HANDLE
        k.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
        k.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
        k.IsProcessInJob.argtypes = [wintypes.HANDLE, wintypes.HANDLE, ctypes.POINTER(wintypes.BOOL)]
        k.QueryInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
        k.ResumeThread.argtypes = [wintypes.HANDLE]
        k.ResumeThread.restype = wintypes.DWORD
        k.GetQueuedCompletionStatus.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD), ctypes.POINTER(ctypes.c_size_t), ctypes.POINTER(ctypes.c_void_p), wintypes.DWORD]
        k.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
        k.TerminateJobObject.argtypes = [wintypes.HANDLE, wintypes.UINT]
        k.DuplicateHandle.argtypes = [wintypes.HANDLE, wintypes.HANDLE, wintypes.HANDLE, ctypes.POINTER(wintypes.HANDLE), wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        k.GetCurrentProcess.restype = wintypes.HANDLE
        k.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
        k.CloseHandle.argtypes = [wintypes.HANDLE]
        self.job = k.CreateJobObjectW(None, None)
        self.port = k.CreateIoCompletionPort(wintypes.HANDLE(-1), None, 0, 1)
        self.root = None
        self.verified = False
        if not self.job or not self.port:
            if self.job: k.CloseHandle(self.job)
            if self.port: k.CloseHandle(self.port)
            self.job = self.port = None
            raise RuntimeError("fixture-job-unavailable")
        association = Association(None, self.port)
        if not k.SetInformationJobObject(self.job, 7, ctypes.byref(association), ctypes.sizeof(association)):
            k.CloseHandle(self.port)
            k.CloseHandle(self.job)
            self.job = self.port = None
            raise RuntimeError("fixture-job-unavailable")

    def spawn(self, args, **kwargs):
        original = _winapi.CreateProcess
        assigned = False
        def create(*values):
            nonlocal assigned
            values = list(values)
            values[5] |= 0x00000004  # CREATE_SUSPENDED; retain Popen's exact handle list.
            process, thread, pid, tid = original(*values)
            current = self.kernel.GetCurrentProcess()
            root = wintypes.HANDLE()
            if not self.kernel.DuplicateHandle(current, int(process), current, ctypes.byref(root), 0, False, 2):
                terminated = self.kernel.TerminateProcess(int(process), 1)
                exited = self.kernel.WaitForSingleObject(int(process), 20000) == 0
                _winapi.CloseHandle(thread)
                _winapi.CloseHandle(process)
                if terminated and exited: self.close()
                raise RuntimeError("fixture-root-cleanup-confirmed" if terminated and exited else "fixture-root-cleanup-uncertain")
            self.root = root
            live = wintypes.BOOL()
            assigned_to_job = bool(self.kernel.AssignProcessToJobObject(self.job, int(process)))
            self.verified = bool(assigned_to_job and self.kernel.IsProcessInJob(int(process), self.job, ctypes.byref(live)) and live.value)
            if not self.verified:
                # No Job-wide action without verified membership. Only this freshly
                # created suspended root may be disposed using its original handle.
                terminated = self.kernel.TerminateProcess(int(process), 1)
                exited = self.kernel.WaitForSingleObject(int(process), 20000) == 0
                _winapi.CloseHandle(thread)
                _winapi.CloseHandle(process)
                if terminated and exited and (not assigned_to_job or self.active() == 0): self.close()
                else: exited = False
                raise RuntimeError("fixture-root-cleanup-confirmed" if terminated and exited else "fixture-root-cleanup-uncertain")
            if self.kernel.ResumeThread(int(thread)) == 0xffffffff:
                result = self.abort()
                _winapi.CloseHandle(thread)
                _winapi.CloseHandle(process)
                raise RuntimeError("fixture-job-cleanup-confirmed" if result else "fixture-job-cleanup-uncertain")
            assigned = True
            return process, thread, pid, tid
        _winapi.CreateProcess = create
        try:
            child = subprocess.Popen(args, **kwargs)
        finally:
            _winapi.CreateProcess = original
        if not assigned:
            raise RuntimeError("fixture-job-admission-failed")
        return child

    def active(self):
        info = Accounting()
        if not self.kernel.QueryInformationJobObject(self.job, 1, ctypes.byref(info), ctypes.sizeof(info), None):
            raise RuntimeError("fixture-job-observation-unavailable")
        return info.active

    def wait_empty(self):
        deadline = time.monotonic() + 20
        while self.active():
            remaining = int(max(0, deadline - time.monotonic()) * 1000)
            code, key, overlap = wintypes.DWORD(), ctypes.c_size_t(), ctypes.c_void_p()
            if not remaining or not self.kernel.GetQueuedCompletionStatus(self.port, ctypes.byref(code), ctypes.byref(key), ctypes.byref(overlap), remaining):
                raise RuntimeError("fixture-job-exit-unverified")
        if self.root and self.kernel.WaitForSingleObject(self.root, 0) != 0:
            raise RuntimeError("fixture-root-exit-unverified")
        self.close()

    def close(self):
        failed = False
        for name in ("root", "port", "job"):
            handle = getattr(self, name)
            if handle:
                if self.kernel.CloseHandle(handle):
                    setattr(self, name, None)
                else:
                    failed = True
        if failed:
            raise RuntimeError("fixture-handle-close-unverified")

    def abort(self):
        if not self.verified or not self.job or not self.root:
            return False
        if not self.kernel.TerminateJobObject(self.job, 1):
            return False
        if self.kernel.WaitForSingleObject(self.root, 20000) != 0:
            return False
        try:
            self.wait_empty()
            return True
        except RuntimeError:
            return False
