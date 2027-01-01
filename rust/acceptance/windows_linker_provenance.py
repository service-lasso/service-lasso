"""Hold native Rust toolchain images and parse fixed version evidence."""
from contextlib import ExitStack
import hashlib
import ctypes
import os
import re
from pathlib import Path

import installed_windows_inputs as inputs
import windows_owned_build
from windows_signed_cargo_identity import HeldPath, hold_directory_chain

LIMIT = 64 * 1024 * 1024
LINKER_LIMIT = 128 * 1024 * 1024


class ProvenanceFailure(ValueError):
    def __init__(self, stage, kind, disposition, detail="not-applicable"):
        super().__init__("tool provenance unavailable")
        self.stage, self.kind, self.disposition, self.detail = stage, kind, disposition, detail


class ImageAdmissionFailure(ValueError):
    def __init__(self, detail, os_error=False):
        super().__init__("tool image admission")
        self.detail, self.os_error = detail, os_error


def local_drive(path):
    path = Path(path)
    text = str(path)
    if os.name != "nt" or not re.match(r"^[A-Za-z]:\\", text) or not path.is_absolute():
        raise ValueError("tool path admission")
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetDriveTypeW.argtypes = [ctypes.c_wchar_p]
    kernel.GetDriveTypeW.restype = ctypes.c_uint32
    if kernel.GetDriveTypeW(path.anchor) != 3:
        raise ValueError("tool path admission")


def file_bytes(path, host, *, linker=False):
    limit = LINKER_LIMIT if linker else LIMIT
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if not data:
        raise ImageAdmissionFailure("empty-image")
    if len(data) > limit:
        raise ImageAdmissionFailure("over-limit")
    try:
        inputs.native(data, host)
    except (ValueError, OSError) as error:
        raise ImageAdmissionFailure("native-image", isinstance(error, OSError)) from None
    return data


def compiler_version(raw, triple):
    version = raw.decode("utf-8").replace("\r\n", "\n")
    fields = {}
    for name in ("release", "commit-hash", "host"):
        values = re.findall(r"^" + re.escape(name) + r": (\S+)$", version, re.MULTILINE)
        if len(values) != 1: raise ValueError("compiler version")
        fields[name] = values[0]
    if fields["host"] != triple or not re.fullmatch(r"[0-9a-f]{40}", fields["commit-hash"]):
        raise ValueError("compiler host")
    return fields


def linker_version(stdout, stderr):
    matches = re.findall(rb"(?m)^LLD ([0-9]+\.[0-9]+\.[0-9]+(?:[-.][A-Za-z0-9.]+)?)\b", stdout + b"\n" + stderr)
    if len(matches) != 1: raise ValueError("linker version")
    return matches[0].decode("ascii")


def acquire(compiler, host, cwd, env, observe_linker=None):
    compiler = Path(compiler)
    triple = {"win32-x64": "x86_64-pc-windows-msvc", "win32-arm64": "aarch64-pc-windows-msvc"}[host]
    stack = ExitStack()
    stage = "compiler-chain"
    detail = "not-applicable"
    try:
        local_drive(compiler)
        _, compiler_chain = hold_directory_chain(stack, compiler.parent)
        compiler_file = stack.enter_context(HeldPath(compiler, False))
        compiler_bytes = file_bytes(compiler, host)
        for item in (*compiler_chain, compiler_file): item.verify()
        stage = "compiler-version"
        version = windows_owned_build.run([str(compiler), "-vV"], cwd=cwd, env=env, timeout=30)
        fields = compiler_version(version, triple)
        stage = "sysroot"
        sysroot_raw = windows_owned_build.run([str(compiler), "--print", "sysroot"], cwd=cwd, env=env, timeout=30)
        sysroot = Path(sysroot_raw.decode("utf-8").strip())
        if not sysroot.is_absolute(): raise ValueError("toolchain root")
        linker = sysroot / "lib/rustlib" / triple / "bin/rust-lld.exe"
        stage = "linker-chain"
        detail = "path"
        local_drive(linker)
        detail = "directory"
        _, linker_chain = hold_directory_chain(stack, linker.parent)
        detail = "file"
        linker_file = stack.enter_context(HeldPath(linker, False))
        if observe_linker is not None:
            observe_linker(linker_file)
        detail = "image-read"
        linker_bytes = file_bytes(linker, host, linker=True)
        detail = "not-applicable"
        stage = "linker-version"
        version_out, version_err = windows_owned_build.run([str(linker), "-flavor", "link", "--version"],
                cwd=cwd, env=env, timeout=30, capture_stderr=True)
        lld_version = linker_version(version_out, version_err)
        stage = "post-recheck"
        for item in (*compiler_chain, compiler_file, *linker_chain, linker_file): item.verify()
        if file_bytes(compiler, host) != compiler_bytes or file_bytes(linker, host, linker=True) != linker_bytes:
            raise ValueError("tool image drift")
        return stack, dict(compiler=compiler, compilerSha=hashlib.sha256(compiler_bytes).hexdigest(),
                           release=fields["release"], commit=fields["commit-hash"], host=triple,
                           linker=linker, linkerHandle=linker_file, linkerSha=hashlib.sha256(linker_bytes).hexdigest(),
                           linkerVersion=lld_version,
                           handles=[*compiler_chain, compiler_file, *linker_chain, linker_file],
                           compilerBytes=compiler_bytes, linkerBytes=linker_bytes)
    except BaseException as error:
        try:
            stack.close()
        except BaseException:
            raise ProvenanceFailure("cleanup", "other", "unknown") from None
        if isinstance(error, windows_owned_build.BuildFailure):
            raise ProvenanceFailure(stage, "build-failure", error.disposition) from None
        kind = "os-error" if isinstance(error, OSError) or (isinstance(error, ImageAdmissionFailure) and error.os_error) else "value-error" if isinstance(error, ValueError) else "other"
        if stage == "linker-chain" and isinstance(error, ImageAdmissionFailure):
            detail = error.detail
        raise ProvenanceFailure(stage, kind, "not-applicable", detail) from None
