"""Hold one generated image; no historical reader is invoked here.

Requires exclusive generated-runner custody; this cannot exclude previously
opened security-only handles or other unmanaged writers.
"""
import ctypes
from ctypes import wintypes
from pathlib import Path
import stat

from windows_snapshot import HeldChain, Info, INVALID, kernel, _native_named_identity, _same_python_identity
from windows_reader_handles import Held as HeldProcess
from windows_reader_image_policy import MAX_IMAGE, validate

kernel.SetFilePointerEx.argtypes = [wintypes.HANDLE, ctypes.c_int64, ctypes.c_void_p, wintypes.DWORD]
kernel.SetFilePointerEx.restype = wintypes.BOOL

class HeldImage:
    def __init__(self, path, digest, machine):
        self.path = Path(path)
        self.digest = digest
        self.machine = machine
        self.handle = None
        self.chain = None
        if not self.path.is_absolute(): raise ValueError('reader image unavailable')
        try:
            self.chain = HeldChain(self.path.parent)
            named = self.path.lstat()
            if not stat.S_ISREG(named.st_mode) or getattr(named, 'st_file_attributes', 0) & 0x400:
                raise ValueError('reader image unavailable')
            self.handle = kernel.CreateFileW(str(self.path), 0x80000080, 1, None, 3, 0x00200000, None)
            if not self.handle or self.handle == INVALID:
                self.handle = None
                raise ValueError('reader image unavailable')
            self.identity = self._identity()
            if (not _same_python_identity(named, self.path.lstat()) or
                    _native_named_identity(self.path, False) != self.identity[:2]):
                raise ValueError('reader image unavailable')
            self.verify()
        except BaseException:
            self.close()
            raise

    def _identity(self):
        row = Info()
        if not self.handle or not kernel.GetFileInformationByHandle(self.handle, ctypes.byref(row)):
            raise ValueError('reader image unavailable')
        size = (row.size_high << 32) | row.size_low
        index = (row.index_high << 32) | row.index_low
        if (row.attributes & 0x410 or row.links != 1 or not index or not 0 < size <= MAX_IMAGE):
            raise ValueError('reader image unavailable')
        return (row.volume, index, row.attributes, row.links, size,
                row.written.dwHighDateTime, row.written.dwLowDateTime)

    def _bytes(self, size):
        if not kernel.SetFilePointerEx(self.handle, 0, None, 0):
            raise ValueError('reader image unavailable')
        result = bytearray()
        buffer = ctypes.create_string_buffer(65536)
        while len(result) < size:
            count = wintypes.DWORD()
            if not kernel.ReadFile(self.handle, buffer, min(len(buffer), size-len(result)), ctypes.byref(count), None) or not count.value:
                raise ValueError('reader image unavailable')
            result.extend(buffer.raw[:count.value])
        return bytes(result)

    def verify(self):
        self.chain.verify()
        before = self._identity()
        if before != self.identity or _native_named_identity(self.path, False) != before[:2]:
            raise ValueError('reader image unavailable')
        validate(self._bytes(before[4]), self.digest, self.machine)
        if self._identity() != before or _native_named_identity(self.path, False) != before[:2]:
            raise ValueError('reader image unavailable')
        self.chain.verify()

    def bind_process(self, pid):
        self.verify()
        held = HeldProcess(pid, self.path, self.digest)
        try:
            self.verify()
            return held
        except BaseException:
            held.close()
            raise

    def close(self):
        first = None
        if self.handle:
            handle, self.handle = self.handle, None
            if not kernel.CloseHandle(handle): first = ValueError('reader image unavailable')
        if self.chain is not None:
            chain, self.chain = self.chain, None
            try: chain.close()
            except BaseException as error:
                if first is None: first = error
        if first is not None: raise first
