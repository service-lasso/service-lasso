"""Held exact generated build output; not an executable-reader admission."""
import ctypes
from windows_reader_image import Info, MAX_IMAGE, kernel
from windows_reader_msvc_held import HeldNativeImage


class GeneratedSource(HeldNativeImage):
    """Allow positive link counts only for a controlled generated source."""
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
