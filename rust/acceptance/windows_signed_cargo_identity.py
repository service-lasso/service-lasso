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
            access = 0x81 if directory else 0x80000000  # directory listing/read access participates in sharing
            handle = kernel.CreateFileW(str(self.path), access, 3 if directory else 1, None, 3, flags, None)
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


def writer_identity(stream):
    """Read the native identity of a newly created file without closing its writer."""
    if os.name == "nt":
        import ctypes
        import msvcrt
        borrowed = HeldPath.__new__(HeldPath)
        borrowed.handle = msvcrt.get_osfhandle(stream.fileno())
        borrowed.directory = False
        borrowed.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        return borrowed._identity()
    info = os.fstat(stream.fileno())
    if not stat.S_ISREG(info.st_mode):
        raise ValueError("signed cargo path type")
    return (info.st_dev, info.st_ino)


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
    chain = [held]
    for component in path.parts[1:]:
        if component in (".", ".."):
            raise ValueError("signed cargo path component")
        current = current / component
        held = stack.enter_context(HeldPath(current, True))
        chain.append(held)
    return held, chain


def reported_parent_class(parent, target, inherited):
    """Classify Cargo's reported parent lexically without disclosing paths."""
    try:
        norm = lambda value: os.path.normcase(os.path.normpath(str(value)))
        parent, target = Path(parent), Path(target)
        if not parent.is_absolute() or not target.is_absolute():
            return "other"
        if norm(parent) == norm(target / "debug/deps"):
            return "expected-deps"
        for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
            raw = inherited.get(key)
            if raw and Path(raw).is_absolute() and norm(raw) != norm(target):
                if os.path.commonpath((norm(parent), norm(raw))) == norm(raw):
                    return "separate-build-layout"
        return "other"
    except (OSError, ValueError, TypeError):
        return "other"


def component_shape(parts):
    import re
    known = {"debug", "release", "deps", "build", "target", "incremental", ".fingerprint", "lasso-api",
             "test", "tests", "bin", "artifacts", "out", "windows_update", "lasso_api"}
    hosts = {"x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"}
    if len(parts) > 8:
        return ["overflow"]
    result = []
    for value in parts:
        value = value.lower()
        if value in known:
            result.append(value)
        elif value in hosts:
            result.append("native-triple")
        elif re.fullmatch(r"[0-9a-f]{8,64}", value):
            result.append("hex")
        elif re.fullmatch(r"[a-z0-9_-]+-[0-9a-f]{8,64}", value):
            result.append("named-hex")
        else:
            result.append("other")
    return result


def physical_parent_class(parent, chain, target_identity):
    matches = [index for index, held in enumerate(chain) if held.identity == target_identity]
    if len(matches) != 1:
        return "outside-target", []
    parts = tuple(part.lower() for part in Path(parent).parts[matches[0] + 1:])
    hosts = {"x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"}
    if len(parts) == 3 and parts[0] in hosts and parts[1:] == ("release", "deps"):
        return "target-native-release-deps", component_shape(parts)
    if parts == ("debug", "deps"):
        return "target-debug-deps", component_shape(parts)
    if parts == ("debug",):
        return "target-debug", component_shape(parts)
    if len(parts) == 3 and parts[0] in hosts and parts[1:] == ("debug", "deps"):
        return "target-native-debug-deps", component_shape(parts)
    if len(parts) == 2 and parts[0] in hosts and parts[1:] == ("debug",):
        return "target-native-debug", component_shape(parts)
    return "target-other", component_shape(parts)


def test_image_name_class(path):
    import re
    name = Path(path).name.lower()
    if name == "windows_update.exe":
        return "exact-test-name"
    if re.fullmatch(r"windows_update-[0-9a-f]{8,64}\.exe", name):
        return "hashed-test-name"
    return "other"


class BindingError(ValueError):
    def __init__(self, reason, layout, cleanup=None):
        super().__init__(reason)
        self.layout = layout
        self.cleanup = cleanup or ["no-job-created"]


def bind(test, target, effective_env=None):
    test, target = Path(test), Path(target)
    effective_env = os.environ if effective_env is None else effective_env
    layout = dict(inheritedTarget=relationship(os.environ.get("CARGO_TARGET_DIR"), target),
                  inheritedBuild=relationship(os.environ.get("CARGO_BUILD_BUILD_DIR"), target),
                  targetEnv=relationship(effective_env.get("CARGO_TARGET_DIR"), target),
                  buildEnv=relationship(effective_env.get("CARGO_BUILD_BUILD_DIR"), target),
                  reportedParent=reported_parent_class(test.parent, target, os.environ),
                  physicalParent="unavailable", physicalShape=[], testName=test_image_name_class(test), cargoParent="unavailable")
    stack = ExitStack()
    reason = "signed cargo parent unavailable"
    try:
        parent, actual_chain = hold_directory_chain(stack, test.parent)
        reason = "signed target directory unavailable"
        target_root, _ = hold_directory_chain(stack, target)
        layout["physicalParent"], layout["physicalShape"] = physical_parent_class(test.parent, actual_chain, target_root.identity)
        if layout["physicalParent"] == "outside-target":
            raise ValueError("signed cargo parent outside target")
        reason = "signed expected directory unavailable"
        expected, _ = hold_directory_chain(stack, target / "debug/deps")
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
        if isinstance(error, ValueError) and str(error) in {"signed cargo directory divergence", "signed cargo parent outside target"}:
            reason = str(error)
        raise BindingError(reason, layout) from None


def admitted_shape(layout):
    return (layout.get("physicalParent"), layout.get("physicalShape")) in (
        ("target-debug-deps", ["debug", "deps"]),
        ("target-native-release-deps", ["native-triple", "release", "deps"]),
    )


def receipt(layout, host, source, run_id, attempt, image_sha, post):
    import re
    relations = {"unset", "matches", "different", "relative", "unavailable"}
    if (type(layout) is not dict or set(layout) != {"inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv", "reportedParent", "physicalParent", "physicalShape", "testName", "cargoParent"}
            or any(type(layout[key]) is not str for key in layout if key != "physicalShape")
            or not admitted_shape(layout)
            or any(layout[key] not in relations for key in ("inheritedTarget", "inheritedBuild", "targetEnv", "buildEnv"))
            or layout["targetEnv"] != "matches" or layout["buildEnv"] != "matches"
            or layout["reportedParent"] not in {"expected-deps", "separate-build-layout", "other"}
            or layout["testName"] != "hashed-test-name"
            or layout["cargoParent"] != "same" or type(host) is not str or host not in {"win32-x64", "win32-arm64"}
            or type(source) is not str or not re.fullmatch(r"[0-9a-f]{40}", source)
            or any(type(value) is not str or not re.fullmatch(r"[1-9][0-9]*", value) for value in (run_id, attempt))
            or type(image_sha) is not str or not re.fullmatch(r"[0-9a-f]{64}", image_sha)
            or type(post) is not str or post not in {"not-observed", "verified"}):
        raise ValueError("signed cargo receipt")
    return dict(qualified=False, scope=host + "-signed-cargo-layout", host=host, testSourceRevision=source,
                runId=run_id, runAttempt=attempt, testImage=image_sha, layout=layout.copy(), parentAndImageHeld=True, postExecution=post)


def write_receipt(path, row):
    import json
    expected = receipt(row["layout"], row["host"], row["testSourceRevision"], row["runId"], row["runAttempt"],
                       row["testImage"], row["postExecution"])
    if json.dumps(row, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError("signed cargo receipt")
    path = Path(path)
    temporary = path.with_suffix(".tmp")
    with temporary.open("w", encoding="utf-8", newline="\n") as stream:
        json.dump(row, stream, separators=(",", ":")); stream.flush(); os.fsync(stream.fileno())
    os.replace(temporary, path)
    if json.loads(path.read_bytes()) != row:
        raise ValueError("signed cargo receipt")
