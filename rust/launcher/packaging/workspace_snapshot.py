"""Generated-fixture snapshot with explicit native Windows lease observation."""
import hashlib
import os
from pathlib import Path
import stat

LEASE = Path('.service-lasso/native-state/lease')
EMPTY = hashlib.sha256(b'').hexdigest()
WORKFLOW = Path('.service-lasso/native-state/workflows/owner.lock')
CUSTODY = Path('.service-lasso/native-state/services/run/demo/custody.lock')
ACTIVE = hashlib.sha256(b'active-custody-v1\n').hexdigest()


def windows_lock_observation(path, expected_size=0):
    """Probe one byte; only ERROR_LOCK_VIOLATION proves an existing lock."""
    import ctypes
    from ctypes import wintypes
    import msvcrt

    class Overlapped(ctypes.Structure):
        _fields_ = [('Internal', ctypes.c_size_t), ('InternalHigh', ctypes.c_size_t),
                    ('Offset', wintypes.DWORD), ('OffsetHigh', wintypes.DWORD),
                    ('hEvent', wintypes.HANDLE)]

    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.LockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD,
                                  wintypes.DWORD, wintypes.DWORD, ctypes.POINTER(Overlapped)]
    kernel.LockFileEx.restype = wintypes.BOOL
    kernel.UnlockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD,
                                    wintypes.DWORD, ctypes.POINTER(Overlapped)]
    kernel.UnlockFileEx.restype = wintypes.BOOL
    fd = os.open(path, os.O_RDWR | os.O_BINARY)
    try:
        opened = os.fstat(fd)
        identity = (opened.st_dev, opened.st_ino)
        if not stat.S_ISREG(opened.st_mode) or opened.st_nlink != 1 or opened.st_size != expected_size:
            raise OSError('invalid opened lease')
        handle = msvcrt.get_osfhandle(fd)
        overlap = Overlapped()
        if kernel.LockFileEx(handle, 0x2 | 0x1, 0, 1, 0, ctypes.byref(overlap)):
            try:
                os.lseek(fd, 0, os.SEEK_SET)
                digest = hashlib.sha256(os.read(fd, expected_size + 1)).hexdigest()
            finally:
                if not kernel.UnlockFileEx(handle, 0, 1, 0, ctypes.byref(overlap)):
                    raise OSError('lease probe unlock failed')
            return False, identity, digest
        if ctypes.get_last_error() == 33:
            return True, identity, None
        raise OSError('lease probe failed')
    finally:
        os.close(fd)


class Snapshotter:
    def __init__(self, root, windows=None, probe=None):
        self.root = root
        self.windows = os.name == 'nt' if windows is None else windows
        self.probe = probe or windows_lock_observation
        self.lease_identity = None
        self.known = {}

    def _lease(self, path, *, expect_held):
        try:
            before = path.lstat()
            if (not stat.S_ISREG(before.st_mode) or before.st_nlink != 1
                or getattr(before, 'st_file_attributes', 0) & 0x400
                or before.st_size != 0 or not before.st_ino):
                raise ValueError('invalid lease')
            identity = (before.st_dev, before.st_ino)
            if self.lease_identity is not None and identity != self.lease_identity:
                raise ValueError('changed lease')
            held, opened_identity, observed_digest = self.probe(path)
            if opened_identity != identity or held != expect_held:
                raise ValueError('unexpected lease lock state or identity')
            digest = EMPTY if held else observed_digest
            after = path.lstat()
            if (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns) != (before.st_dev, before.st_ino, 0, before.st_mtime_ns):
                raise ValueError('changed lease')
            if digest != EMPTY:
                raise ValueError('nonempty lease')
            self.lease_identity = identity
            return ('lease', identity, before.st_size, before.st_mtime_ns, held, digest)
        except (OSError, ValueError):
            raise RuntimeError('workspace hash read failed: native-lease') from None

    def _member(self, path, relative, *, held, size, digest):
        try:
            before = path.lstat()
            if (not stat.S_ISREG(before.st_mode) or before.st_nlink != 1
                or getattr(before, 'st_file_attributes', 0) & 0x400
                or before.st_size != size or not before.st_ino):
                raise ValueError('invalid lock member')
            identity = (before.st_dev, before.st_ino)
            previous = self.known.get(relative)
            if previous is not None and identity != previous:
                raise ValueError('changed lock member')
            locked, opened_identity, observed = self.probe(path, size)
            if locked != held or opened_identity != identity or (not held and observed != digest):
                raise ValueError('unexpected lock member')
            after = path.lstat()
            if (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns) != (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns):
                raise ValueError('changed lock member')
            self.known[relative] = identity
            return ('locked-member', identity, size, before.st_mtime_ns, held, digest)
        except (OSError, ValueError):
            raise RuntimeError('workspace hash read failed: locked-member') from None

    def verify_retired_members(self):
        if self.windows:
            for relative in list(self.known):
                self._member(self.root / relative, relative, held=False, size=0, digest=EMPTY)
            self.known.clear()

    def hashes(self, *, expect_held=True):
        result = {}
        seen_lease = False
        for path in self.root.rglob('*'):
            relative = path.relative_to(self.root)
            category = 'native-lease' if relative == LEASE else 'native-state-member' if LEASE.parent in relative.parents else 'workspace-member'
            try:
                metadata = path.lstat()
                if getattr(metadata, 'st_file_attributes', 0) & 0x400:
                    raise OSError('redirected member')
                if stat.S_ISDIR(metadata.st_mode):
                    continue
                if not stat.S_ISREG(metadata.st_mode):
                    raise OSError('non-regular member')
                if self.windows and relative == LEASE:
                    result[str(relative)] = self._lease(path, expect_held=expect_held)
                    seen_lease = True
                elif self.windows and relative in (WORKFLOW, CUSTODY):
                    active = expect_held and relative == CUSTODY
                    result[str(relative)] = self._member(path, relative, held=expect_held, size=18 if active else 0, digest=ACTIVE if active else EMPTY)
                else:
                    result[str(relative)] = hashlib.sha256(path.read_bytes()).hexdigest()
            except OSError:
                raise RuntimeError('workspace hash read failed: ' + category) from None
        if self.windows and not seen_lease:
            raise RuntimeError('workspace hash read failed: native-lease')
        return result

    def verify_retired_lease(self):
        if self.windows:
            if self.lease_identity is None:
                raise RuntimeError('workspace hash read failed: native-lease')
            self._lease(self.root / LEASE, expect_held=False)
