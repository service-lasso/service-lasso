"""Fixture-only direct crash checkpoint; no process termination or adoption."""
import os
from pathlib import Path
import select
import stat
import sys
import time

ACTIVE = b"active-custody-v1\n"


def require(value):
    if not value:
        raise RuntimeError("direct-checkpoint-unavailable")


class Marker:
    """Hold the named marker without preventing its owner's write or retirement."""
    def __init__(self, path):
        self.path = Path(path)
        self.handle = None
        if os.name == "nt":
            self._open_windows()
        elif sys.platform == "linux":
            self.handle = os.open(self.path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
        else:
            raise RuntimeError("direct-checkpoint-platform")
        try:
            self.identity = self._identity(self.handle)
            if os.name == "nt":
                self.verify_windows_active()
            else:
                self.verify(ACTIVE)
        except BaseException:
            self.close()
            raise

    def _open_windows(self):
        import ctypes
        from ctypes import wintypes
        self.ctypes = ctypes
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        k = self.kernel
        k.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
        k.CreateFileW.restype = wintypes.HANDLE
        k.CloseHandle.argtypes = [wintypes.HANDLE]
        k.GetFileInformationByHandle.argtypes = [wintypes.HANDLE, ctypes.c_void_p]
        k.SetFilePointerEx.argtypes = [wintypes.HANDLE, ctypes.c_longlong, ctypes.c_void_p, wintypes.DWORD]
        k.ReadFile.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD), ctypes.c_void_p]
        k.GetFileSizeEx.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_longlong)]
        k.LockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
        k.UnlockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
        self.handle = self._windows_open()

    def _windows_open(self):
        handle = self.kernel.CreateFileW(str(self.path), 0x80000000, 7, None, 3, 0x00200000, None)
        require(handle not in (None, self.ctypes.c_void_p(-1).value))
        return handle

    def _identity(self, handle):
        if os.name != "nt":
            info = os.fstat(handle)
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_uid == os.geteuid() and not info.st_mode & 0o077)
            return (info.st_dev, info.st_ino)
        from ctypes import wintypes
        class Info(self.ctypes.Structure):
            _fields_ = [("attributes", wintypes.DWORD), ("created", wintypes.FILETIME), ("accessed", wintypes.FILETIME), ("written", wintypes.FILETIME), ("volume", wintypes.DWORD), ("sizeHigh", wintypes.DWORD), ("sizeLow", wintypes.DWORD), ("links", wintypes.DWORD), ("indexHigh", wintypes.DWORD), ("indexLow", wintypes.DWORD)]
        info = Info()
        require(bool(self.kernel.GetFileInformationByHandle(handle, self.ctypes.byref(info))))
        require(not info.attributes & (0x400 | 0x10) and info.links == 1 and (info.indexHigh or info.indexLow))
        return (info.volume, info.indexHigh, info.indexLow)

    def verify_windows_active(self):
        # The owner verifies ACTIVE under its exclusive lock before spawning the
        # observed fixture. Do not attempt an observer read through that lock.
        from ctypes import wintypes
        class Overlapped(self.ctypes.Structure):
            _fields_ = [("internal", self.ctypes.c_size_t), ("internalHigh", self.ctypes.c_size_t), ("offset", wintypes.DWORD), ("offsetHigh", wintypes.DWORD), ("event", wintypes.HANDLE)]
        require(self._identity(self.handle) == self.identity)
        other = self._windows_open()
        try:
            require(self._identity(other) == self.identity)
        finally:
            self.kernel.CloseHandle(other)
        size = self.ctypes.c_longlong()
        require(bool(self.kernel.GetFileSizeEx(self.handle, self.ctypes.byref(size))) and size.value == len(ACTIVE))
        overlap = Overlapped()
        if self.kernel.LockFileEx(self.handle, 3, 0, 0xffffffff, 0xffffffff, self.ctypes.byref(overlap)):
            require(bool(self.kernel.UnlockFileEx(self.handle, 0, 0xffffffff, 0xffffffff, self.ctypes.byref(overlap))))
            raise RuntimeError("direct-checkpoint-unavailable")
        require(self.ctypes.get_last_error() == 33)
        require(self._identity(self.handle) == self.identity)
        require(bool(self.kernel.GetFileSizeEx(self.handle, self.ctypes.byref(size))) and size.value == len(ACTIVE))
        other = self._windows_open()
        try:
            require(self._identity(other) == self.identity)
        finally:
            self.kernel.CloseHandle(other)

    def verify(self, expected):
        require(self.handle is not None and expected in (ACTIVE, b""))
        if os.name == "nt":
            require(expected == b"")
        require(self._identity(self.handle) == self.identity)
        if os.name == "nt":
            other = self._windows_open()
            try:
                require(self._identity(other) == self.identity)
            finally:
                self.kernel.CloseHandle(other)
            require(bool(self.kernel.SetFilePointerEx(self.handle, 0, None, 0)))
            buf = self.ctypes.create_string_buffer(64)
            from ctypes import wintypes
            length = wintypes.DWORD()
            require(bool(self.kernel.ReadFile(self.handle, buf, 64, self.ctypes.byref(length), None)))
            data = buf.raw[:length.value]
        else:
            named = os.stat(self.path, follow_symlinks=False)
            require(stat.S_ISREG(named.st_mode) and (named.st_dev, named.st_ino) == self.identity)
            data = os.pread(self.handle, 64, 0)
        require(data == expected and self._identity(self.handle) == self.identity)
        if os.name == "nt":
            other = self._windows_open()
            try:
                require(self._identity(other) == self.identity)
            finally:
                self.kernel.CloseHandle(other)
        else:
            named = os.stat(self.path, follow_symlinks=False)
            require(stat.S_ISREG(named.st_mode) and (named.st_dev, named.st_ino) == self.identity)

    def close(self):
        if self.handle is not None:
            if os.name == "nt":
                require(bool(self.kernel.CloseHandle(self.handle)))
            else:
                os.close(self.handle)
            self.handle = None


def linux_children(pid):
    found = set()
    for task in Path(f"/proc/{pid}/task").iterdir():
        found.update(int(value) for value in (task / "children").read_text().split())
    return found


def windows_parents():
    import ctypes
    from ctypes import wintypes
    class Entry(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD), ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD), ("parent", wintypes.DWORD), ("priority", wintypes.LONG), ("flags", wintypes.DWORD), ("name", wintypes.WCHAR * 260)]
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(Entry)]
    kernel.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(Entry)]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    snapshot = kernel.CreateToolhelp32Snapshot(2, 0)
    require(snapshot not in (None, ctypes.c_void_p(-1).value))
    parents = {}
    try:
        entry = Entry(); entry.size = ctypes.sizeof(entry)
        require(bool(kernel.Process32FirstW(snapshot, ctypes.byref(entry))))
        while True:
            parents[entry.pid] = entry.parent
            if not kernel.Process32NextW(snapshot, ctypes.byref(entry)):
                require(ctypes.get_last_error() == 18)
                break
        return parents
    finally:
        require(bool(kernel.CloseHandle(snapshot)))


def descendant_tree(root):
    windows = windows_parents() if os.name == "nt" else None
    tree = {}; queue = [root]
    while queue:
        parent = queue.pop()
        children = ({pid for pid, ppid in windows.items() if ppid == parent} if windows is not None else linux_children(parent))
        for child in children:
            require(child != root and child not in tree and len(tree) < 16)
            tree[child] = parent
            queue.append(child)
    return tree


class Processes:
    """Hold only descendants of the fresh fixture owner and observe their exits."""
    def __init__(self, owner, binaries):
        self.owner = owner
        self.handles = []
        self.image_fds = {}
        require(owner.poll() is None)
        try:
            for name, path in binaries.items():
                before = os.lstat(path)
                require(stat.S_ISREG(before.st_mode) and not getattr(before, "st_file_attributes", 0) & 0x400)
                flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
                fd = os.open(path, flags)
                self.image_fds[name] = (fd, path)
                require(os.path.samestat(before, os.fstat(fd)))
            tree = descendant_tree(owner.pid)
            classes = {}
            if os.name == "nt":
                import ctypes
                from ctypes import wintypes
                self.ctypes = ctypes; self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
                self.kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
                self.kernel.OpenProcess.restype = wintypes.HANDLE
                self.kernel.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
                self.kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
                self.kernel.CloseHandle.argtypes = [wintypes.HANDLE]
                self.kernel.GetProcessId.argtypes = [wintypes.HANDLE]
                self.kernel.GetProcessId.restype = wintypes.DWORD
                self.kernel.GetProcessTimes.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.FILETIME), ctypes.POINTER(wintypes.FILETIME), ctypes.POINTER(wintypes.FILETIME), ctypes.POINTER(wintypes.FILETIME)]
                def creation(handle):
                    born, exited, kernel, user = (wintypes.FILETIME() for _ in range(4))
                    require(bool(self.kernel.GetProcessTimes(handle, ctypes.byref(born), ctypes.byref(exited), ctypes.byref(kernel), ctypes.byref(user))))
                    return (born.dwHighDateTime << 32) | born.dwLowDateTime
                require(self.kernel.GetProcessId(int(owner._handle)) == owner.pid)
                require(self.kernel.WaitForSingleObject(int(owner._handle), 0) == 258)
                created = {owner.pid: creation(int(owner._handle))}
            for pid, parent in tree.items():
                if os.name == "nt":
                    handle = self.kernel.OpenProcess(0x00100000 | 0x1000, False, pid)
                    require(bool(handle)); self.handles.append(handle)
                    require(self.kernel.WaitForSingleObject(handle, 0) == 258 and self.kernel.GetProcessId(handle) == pid)
                    require(parent in created)
                    created[pid] = creation(handle)
                    validate_creation(created[parent], created[pid])
                    size = wintypes.DWORD(32768); image = ctypes.create_unicode_buffer(size.value)
                    require(bool(self.kernel.QueryFullProcessImageNameW(handle, 0, image, ctypes.byref(size))))
                    image_stat = os.stat(image.value)
                    matches = [name for name, (fd, _) in self.image_fds.items() if os.path.samestat(image_stat, os.fstat(fd))]
                    require(self.kernel.WaitForSingleObject(handle, 0) == 258)
                elif sys.platform == "linux":
                    handle = os.pidfd_open(pid); self.handles.append(handle)
                    poll = select.poll(); poll.register(handle, select.POLLIN)
                    require(not poll.poll(0))
                    image = os.stat(f"/proc/{pid}/exe")
                    matches = [name for name, (fd, _) in self.image_fds.items() if os.path.samestat(image, os.fstat(fd))]
                    require(not poll.poll(0))
                else:
                    raise RuntimeError("direct-checkpoint-platform")
                require(len(matches) == 1)
                classes[pid] = matches[0]
            require(owner.poll() is None and descendant_tree(owner.pid) == tree)
            self.verify_images()
            direct = {pid: classes[pid] for pid, parent in tree.items() if parent == owner.pid}
            require(sorted(direct.values()) == ["api", "custodian"])
            custodian = next(pid for pid, name in direct.items() if name == "custodian")
            roots = [pid for pid, parent in tree.items() if parent == custodian]
            require(len(roots) == 1 and classes[roots[0]] == "fixture")
            leaves = [pid for pid, parent in tree.items() if parent == roots[0]]
            require(len(leaves) == 1 and classes[leaves[0]] == "fixture" and len(tree) == 4)
        except BaseException:
            self.close()
            raise

    def verify_images(self):
        for fd, path in self.image_fds.values():
            current = os.lstat(path)
            require(stat.S_ISREG(current.st_mode) and not getattr(current, "st_file_attributes", 0) & 0x400 and os.path.samestat(current, os.fstat(fd)))

    def wait(self, deadline):
        for handle in self.handles:
            remaining = max(0, int((deadline - time.monotonic()) * 1000))
            if os.name == "nt":
                require(self.kernel.WaitForSingleObject(handle, remaining) == 0)
            else:
                poll = select.poll(); poll.register(handle, select.POLLIN)
                require(bool(poll.poll(remaining)))
        self.verify_images()

    def close(self):
        for handle in self.handles:
            if os.name == "nt":
                require(bool(self.kernel.CloseHandle(handle)))
            else:
                os.close(handle)
        self.handles.clear()
        for fd, _ in self.image_fds.values():
            os.close(fd)
        self.image_fds.clear()


def validate_creation(parent, child):
    require(parent > 0 and child >= parent)


def same_tree(before, after):
    require(before == after)


def full_tree(root):
    result = {}
    for path in Path(root).rglob("*"):
        info = path.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400)
        key = str(path.relative_to(root))
        if stat.S_ISDIR(info.st_mode):
            result[key] = ("directory", None)
        else:
            require(stat.S_ISREG(info.st_mode))
            result[key] = ("file", path.read_bytes())
    return result
