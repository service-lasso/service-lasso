"""Generated-only checkpoint controls; no product processes or service state."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from cooperative_direct_checkpoint import ACTIVE, Marker, full_tree, same_tree, validate_creation

# The Windows control uses a distinct fixture process holding the same native
# exclusive lock as the custodian. Its only inputs are the generated test file
# and a one-byte retirement signal; it performs no product operation.
WINDOWS_LOCK_OWNER = r'''
import ctypes,sys
from ctypes import wintypes
class Overlapped(ctypes.Structure):
    _fields_=[('internal',ctypes.c_size_t),('internalHigh',ctypes.c_size_t),('offset',wintypes.DWORD),('offsetHigh',wintypes.DWORD),('event',wintypes.HANDLE)]
k=ctypes.WinDLL('kernel32',use_last_error=True)
k.CreateFileW.argtypes=[wintypes.LPCWSTR,wintypes.DWORD,wintypes.DWORD,ctypes.c_void_p,wintypes.DWORD,wintypes.DWORD,wintypes.HANDLE]
k.CreateFileW.restype=wintypes.HANDLE
k.LockFileEx.argtypes=[wintypes.HANDLE,wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,ctypes.c_void_p]
k.UnlockFileEx.argtypes=[wintypes.HANDLE,wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,ctypes.c_void_p]
k.SetFilePointerEx.argtypes=[wintypes.HANDLE,ctypes.c_longlong,ctypes.c_void_p,wintypes.DWORD]
k.SetEndOfFile.argtypes=[wintypes.HANDLE]
k.FlushFileBuffers.argtypes=[wintypes.HANDLE]
k.CloseHandle.argtypes=[wintypes.HANDLE]
h=k.CreateFileW(sys.argv[1],0xc0000000,7,None,3,0x00200000,None)
if h in (None,ctypes.c_void_p(-1).value):sys.exit(2)
o=Overlapped()
if not k.LockFileEx(h,3,0,0xffffffff,0xffffffff,ctypes.byref(o)):sys.exit(3)
sys.stdout.buffer.write(b'ready\n');sys.stdout.buffer.flush()
sys.stdin.buffer.read(1)
if not k.SetFilePointerEx(h,0,None,0) or not k.SetEndOfFile(h) or not k.FlushFileBuffers(h):sys.exit(4)
if not k.UnlockFileEx(h,0,0xffffffff,0xffffffff,ctypes.byref(o)):sys.exit(5)
if not k.CloseHandle(h):sys.exit(6)
'''


class DirectCheckpoint(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.path = self.root / "marker"
        self.owner = None
        self.addCleanup(self.retire_owner)

    def retire_owner(self):
        if self.owner is not None:
            if self.owner.poll() is None:
                self.owner.stdin.write(b"x")
                self.owner.stdin.close()
            self.assertEqual(self.owner.wait(timeout=10), 0)
            self.owner.stdout.close()
            self.owner = None

    def marker(self):
        self.path.write_bytes(ACTIVE)
        if os.name == "nt":
            self.owner = subprocess.Popen([sys.executable, "-B", "-c", WINDOWS_LOCK_OWNER, str(self.path)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            self.assertEqual(self.owner.stdout.readline(), b"ready\n")
        else:
            self.path.chmod(0o600)
        held = Marker(self.path)
        self.addCleanup(held.close)
        return held

    def test_active_to_retired_and_late_writer(self):
        held = self.marker()
        with self.assertRaises(RuntimeError): held.verify(b"")
        if os.name == "nt": self.retire_owner()
        else: self.path.write_bytes(b"")
        held.verify(b"")
        self.path.write_bytes(b"late")
        with self.assertRaises(RuntimeError): held.verify(b"")

    def test_missing_dirty_and_replaced_refused(self):
        with self.assertRaises((OSError, RuntimeError)): Marker(self.path)
        self.path.write_bytes(b"dirty")
        if os.name != "nt": self.path.chmod(0o600)
        with self.assertRaises(RuntimeError): Marker(self.path)
        self.path.unlink()
        held = self.marker()
        replacement = self.root / "replacement"
        replacement.write_bytes(ACTIVE)
        if os.name == "nt":
            # Windows denies replacement while the original handle is held,
            # even after the lock owner retires. Exercise named-identity
            # mismatch using a distinct, real empty file handle instead.
            with self.assertRaises(PermissionError): os.replace(replacement, self.path)
            self.retire_owner()
            replacement.write_bytes(b"")
            with self.assertRaises(PermissionError): os.replace(replacement, self.path)
            original = held.path
            try:
                held.path = replacement
                different = held._windows_open()
            finally:
                held.path = original
            with patch.object(held, "_windows_open", return_value=different):
                with self.assertRaises(RuntimeError): held.verify(b"")
        else:
            replacement.chmod(0o600)
            os.replace(replacement, self.path)
            with self.assertRaises(RuntimeError): held.verify(ACTIVE)

    def test_stale_parent_identity_refused(self):
        validate_creation(100, 100)
        validate_creation(100, 101)
        for parent, child in ((100, 99), (0, 1)):
            with self.assertRaises(RuntimeError): validate_creation(parent, child)

    def test_unrelated_tree_mutation_refused(self):
        (self.root / "data").mkdir()
        (self.root / "data/effects").write_bytes(b"x")
        before = full_tree(self.root)
        same_tree(before, full_tree(self.root))
        (self.root / "data/effects").write_bytes(b"changed")
        with self.assertRaises(RuntimeError): same_tree(before, full_tree(self.root))
        (self.root / "data/effects").write_bytes(b"x")
        (self.root / "other").mkdir()
        with self.assertRaises(RuntimeError): same_tree(before, full_tree(self.root))


if __name__ == "__main__":
    unittest.main()
