"""Held native tool images and directories for a generated MSVC control.

These objects establish selected-input custody, not process invocation proof.
"""
import hashlib
from pathlib import Path
import stat
from windows_reader_image import HeldImage
from windows_snapshot import HeldChain, INVALID, kernel, _native_named_identity, _same_python_identity


class HeldNativeImage(HeldImage):
    """Derive the digest from one held handle, then validate native PE and identity."""
    def __init__(self, path, machine):
        self.path = Path(path)
        self.machine = machine
        self.digest = None
        self.handle = None
        self.chain = None
        if not self.path.is_absolute(): raise ValueError('native tool unavailable')
        try:
            self.chain = HeldChain(self.path.parent)
            if any(not identity[1] for _, _, identity in self.chain.held):
                raise ValueError('native tool unavailable')
            named = self.path.lstat()
            if not stat.S_ISREG(named.st_mode) or getattr(named, 'st_file_attributes', 0) & 0x400:
                raise ValueError('native tool unavailable')
            self.handle = kernel.CreateFileW(str(self.path), 0x80000080, 1, None, 3, 0x00200000, None)
            if not self.handle or self.handle == INVALID:
                self.handle = None
                raise ValueError('native tool unavailable')
            self.identity = self._identity()
            if (not _same_python_identity(named, self.path.lstat()) or
                    _native_named_identity(self.path, False) != self.identity[:2]):
                raise ValueError('native tool unavailable')
            self.digest = hashlib.sha256(self._bytes(self.identity[4])).hexdigest()
            self.verify()
        except BaseException as primary:
            try: self.close()
            except BaseException as cleanup: raise primary from cleanup
            raise


class HeldDirectories:
    """Hold bounded directory chains and refuse zero or changing identities."""
    def __init__(self, paths):
        self.chains = []
        if not paths or len(paths) > 128: raise ValueError('native directories unavailable')
        try:
            for path in paths:
                chain = HeldChain(path)
                self.chains.append(chain)
                if any(not identity[1] for _, _, identity in chain.held):
                    raise ValueError('native directories unavailable')
            self.verify()
        except BaseException as primary:
            try: self.close()
            except BaseException as cleanup: raise primary from cleanup
            raise

    def verify(self):
        for chain in self.chains: chain.verify()

    def close(self):
        first = None
        for chain in reversed(self.chains):
            try: chain.close()
            except BaseException as error:
                if first is None: first = error
        self.chains.clear()
        if first is not None: raise first


class HeldDataFile(HeldNativeImage):
    """Hold and recheck a bounded non-PE initializer dependency by exact bytes."""
    def __init__(self, path):
        super().__init__(path, 'not-an-image')

    def verify(self):
        self.chain.verify()
        before = self._identity()
        if before != self.identity or _native_named_identity(self.path, False) != before[:2]:
            raise ValueError('initializer input unavailable')
        if hashlib.sha256(self._bytes(before[4])).hexdigest() != self.digest:
            raise ValueError('initializer input unavailable')
        if self._identity() != before or _native_named_identity(self.path, False) != before[:2]:
            raise ValueError('initializer input unavailable')
        self.chain.verify()
