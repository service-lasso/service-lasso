"""Held exact generated build output; not an executable-reader admission."""
import ctypes
import hashlib
from pathlib import Path
import stat
from windows_reader_image import Info, MAX_IMAGE, INVALID, kernel, validate
from windows_reader_msvc_held import HeldNativeImage
from windows_snapshot import HeldChain, _same_python_identity


def named_identity(path):
    # Source-only equivalent of the strict named check, with positive link count.
    handle = kernel.CreateFileW(str(path), 0x00000080, 7, None, 3, 0x00200000, None)
    if not handle or handle == INVALID: raise ValueError('generated source unavailable')
    try:
        row = Info()
        if (not kernel.GetFileInformationByHandle(handle, ctypes.byref(row))
                or row.attributes & 0x410 or row.links < 1):
            raise ValueError('generated source unavailable')
        index = (row.index_high << 32) | row.index_low
        if not index: raise ValueError('generated source unavailable')
        return row.volume, index
    finally:
        if not kernel.CloseHandle(handle): raise ValueError('generated source unavailable')


class GeneratedSource(HeldNativeImage):
    """Allow positive link counts only for a controlled generated source."""
    def __init__(self, path, machine):
        self.path = Path(path); self.machine = machine; self.digest = None
        self.handle = None; self.chain = None
        if not self.path.is_absolute(): raise ValueError('generated source unavailable')
        try:
            self.chain = HeldChain(self.path.parent)
            if any(not identity[1] for _, _, identity in self.chain.held):
                raise ValueError('generated source unavailable')
            named = self.path.lstat()
            if not stat.S_ISREG(named.st_mode) or getattr(named, 'st_file_attributes', 0) & 0x400:
                raise ValueError('generated source unavailable')
            self.handle = kernel.CreateFileW(str(self.path), 0x80000080, 1, None, 3, 0x00200000, None)
            if not self.handle or self.handle == INVALID:
                self.handle = None
                raise ValueError('generated source unavailable')
            self.identity = self._identity()
            if (not _same_python_identity(named, self.path.lstat()) or named_identity(self.path) != self.identity[:2]):
                raise ValueError('generated source unavailable')
            self.digest = hashlib.sha256(self._bytes(self.identity[4])).hexdigest()
            self.verify()
        except BaseException as primary:
            try: self.close()
            except BaseException as cleanup: raise primary from cleanup
            raise

    def _identity(self):
        row = Info()
        if not self.handle or not kernel.GetFileInformationByHandle(self.handle, ctypes.byref(row)):
            raise ValueError('generated source unavailable')
        size = (row.size_high << 32) | row.size_low
        index = (row.index_high << 32) | row.index_low
        if (row.attributes & 0x410 or row.links < 1 or not index or not 0 < size <= MAX_IMAGE):
            raise ValueError('generated source unavailable')
        return (row.volume, index, row.attributes, row.links, size,
                row.written.dwHighDateTime, row.written.dwLowDateTime)

    def verify(self):
        self.chain.verify()
        before = self._identity()
        if before != self.identity or named_identity(self.path) != before[:2]:
            raise ValueError('generated source unavailable')
        validate(self._bytes(before[4]), self.digest, self.machine)
        if self._identity() != before or named_identity(self.path) != before[:2]:
            raise ValueError('generated source unavailable')
        self.chain.verify()
