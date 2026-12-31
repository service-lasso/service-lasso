"""Observe actual gateway/API images only among this generated test Job's members."""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import threading

from windows_owned_job import query, in_job
from windows_process_handles import Held, open_process, close_handle, image_name, QUERY, SYNCHRONIZE


class ProcessList(ctypes.Structure):
    _fields_ = [("assigned", wintypes.DWORD), ("count", wintypes.DWORD), ("pids", ctypes.c_size_t * 4096)]


class Images:
    def __init__(self, job, expected):
        self.job, self.expected = job, expected
        self.handles = {}
        self.error = None
        self.stop_event = threading.Event()
        self.thread = threading.Thread(target=self._watch, daemon=True)
        self.thread.start()

    def _watch(self):
        try:
            while not self.stop_event.is_set():
                row = ProcessList()
                if not query(self.job.handle, 3, ctypes.byref(row), ctypes.sizeof(row), None):
                    raise ValueError("job image observation unavailable")
                if row.count > len(row.pids) or row.assigned > len(row.pids):
                    raise ValueError("job image observation overflow")
                for pid in row.pids[:row.count]:
                    probe = open_process(QUERY | SYNCHRONIZE, False, pid)
                    if not probe:
                        continue
                    try:
                        member = wintypes.BOOL()
                        if not in_job(probe, self.job.handle, ctypes.byref(member)) or not member.value:
                            continue
                        buf = ctypes.create_unicode_buffer(32768); size = wintypes.DWORD(len(buf))
                        if not image_name(probe, 0, buf, ctypes.byref(size)):
                            continue
                        for label, (path, sha) in self.expected.items():
                            if label in self.handles:
                                continue
                            try:
                                matches = os.path.samefile(buf.value, path)
                            except OSError:
                                continue
                            if matches:
                                held = Held(int(pid), Path(path), sha)
                                current = wintypes.BOOL()
                                if not in_job(held.handle, self.job.handle, ctypes.byref(current)) or not current.value:
                                    held.close()
                                    raise ValueError("job image membership changed")
                                self.handles[label] = held
                    finally:
                        if not close_handle(probe):
                            raise ValueError("job image handle close")
                self.stop_event.wait(.01)
        except BaseException:
            self.error = "job image observation failed"

    def finish(self):
        self.stop_event.set()
        self.thread.join(timeout=15)
        if self.thread.is_alive() or self.error or set(self.handles) != set(self.expected):
            raise ValueError("job images not observed")
        if not all(handle.exited(0) for handle in self.handles.values()):
            raise ValueError("job images still live")

    def close(self):
        self.stop_event.set()
        self.thread.join(timeout=15)
        if self.thread.is_alive():
            raise ValueError("job image observer still live")
        failed = False
        for held in self.handles.values():
            try:
                held.close()
            except OSError:
                failed = True
        if failed:
            raise ValueError("job image handle close")
