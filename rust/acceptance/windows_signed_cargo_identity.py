"""Hold native identities for one generated Cargo test path; never emit paths."""
from contextlib import ExitStack
import os
from pathlib import Path
import stat


class HeldPath:
    def __init__(self, path, directory):
        self.path = Path(path)
        self.directory = directory
        self.handle = None
        if not self.path.is_absolute():
            raise ValueError("signed cargo relative path")
        if os.name == "nt":
            import ctypes
            from ctypes import wintypes
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                          wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
            kernel.CreateFileW.restype = wintypes.HANDLE
            kernel.CloseHandle.argtypes = [wintypes.HANDLE]
            self.kernel = kernel
            flags = 0x00200000 | (0x02000000 if directory else 0)
            # Hold files against writes/deletes; directories allow ordinary
            # child writes but deny replacement for the entire held chain.
            handle = kernel.CreateFileW(str(self.path), 0x80, 3 if directory else 1, None, 3, flags, None)
            if not handle or handle == ctypes.c_void_p(-1).value:
                raise ctypes.WinError(ctypes.get_last_error())
            self.handle = handle
        else:
            flags = os.O_RDONLY | os.O_NOFOLLOW | (os.O_DIRECTORY if directory else 0)
            self.handle = os.open(self.path, flags)
        try:
            self.identity = self._identity()
        except BaseException:
            self.close()
            raise

    def _identity(self):
        if os.name == "nt":
            import ctypes
            from ctypes import wintypes
            class Info(ctypes.Structure):
                _fields_ = [("attributes", wintypes.DWORD), ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME),
                            ("written", wintypes.FILETIME), ("volume", wintypes.DWORD), ("sizeHigh", wintypes.DWORD),
                            ("sizeLow", wintypes.DWORD), ("links", wintypes.DWORD), ("indexHigh", wintypes.DWORD),
                            ("indexLow", wintypes.DWORD)]
            self.kernel.GetFileInformationByHandle.argtypes = [wintypes.HANDLE, ctypes.POINTER(Info)]
            info = Info()
            if not self.kernel.GetFileInformationByHandle(self.handle, ctypes.byref(info)):
                raise ctypes.WinError(ctypes.get_last_error())
            if info.attributes & 0x400 or bool(info.attributes & 0x10) != self.directory:
                raise ValueError("signed cargo path type")
            return (info.volume, info.indexHigh, info.indexLow)
        info = os.fstat(self.handle)
        if not (stat.S_ISDIR(info.st_mode) if self.directory else stat.S_ISREG(info.st_mode)):
            raise ValueError("signed cargo path type")
        return (info.st_dev, info.st_ino)

    def verify(self):
        with HeldPath(self.path, self.directory) as named:
            if self._identity() != self.identity or named.identity != self.identity:
                raise ValueError("signed cargo identity changed")

    def close(self):
        if self.handle is not None:
            handle, self.handle = self.handle, None
            if os.name == "nt":
                if not self.kernel.CloseHandle(handle):
                    raise OSError("signed cargo handle close")
            else:
                os.close(handle)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def relationship(value, expected):
    if not value:
        return "unset"
    try:
        path = Path(value)
        if not path.is_absolute():
            return "relative"
        return "matches" if os.path.normcase(os.path.normpath(str(path))) == os.path.normcase(os.path.normpath(str(expected))) else "different"
    except (OSError, ValueError, TypeError):
        return "unavailable"


def hold_directory_chain(stack, path):
    """Hold each absolute ancestor without following a reparse point."""
    path = Path(path)
    if not path.is_absolute() or not path.anchor:
        raise ValueError("signed cargo relative path")
    current = Path(path.anchor)
    held = stack.enter_context(HeldPath(current, True))
    for component in path.parts[1:]:
        if component in (".", ".."):
            raise ValueError("signed cargo path component")
        current = current / component
        held = stack.enter_context(HeldPath(current, True))
    return held


class BindingError(ValueError):
    def __init__(self, reason, layout):
        super().__init__(reason)
        self.layout = layout


def bind(test, target):
    test, target = Path(test), Path(target)
    layout = dict(targetEnv=relationship(os.environ.get("CARGO_TARGET_DIR"), target),
                  buildEnv=relationship(os.environ.get("CARGO_BUILD_BUILD_DIR"), target), cargoParent="unavailable")
    stack = ExitStack()
    reason = "signed cargo parent unavailable"
    try:
        parent = hold_directory_chain(stack, test.parent)
        reason = "signed expected directory unavailable"
        expected = hold_directory_chain(stack, target / "debug/deps")
        if parent.identity != expected.identity:
            layout["cargoParent"] = "different"
            raise ValueError("signed cargo directory divergence")
        layout["cargoParent"] = "same"
        reason = "signed cargo image unavailable"
        image = stack.enter_context(HeldPath(test, False))
        parent.verify(); expected.verify(); image.verify()
        return stack, (parent, expected, image), layout
    except BaseException as error:
        stack.close()
        if isinstance(error, ValueError) and str(error) == "signed cargo directory divergence":
            reason = "signed cargo directory divergence"
        raise BindingError(reason, layout) from None
