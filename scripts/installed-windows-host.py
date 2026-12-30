"""Fail closed unless this interpreter and compiler run on the requested native Windows host.

This is a host preflight, not an installed journey or qualification receipt.
"""
import ctypes
import os
from pathlib import Path
import platform
import re
import subprocess
import sys

MACHINES = {"win32-x64": (0x8664, "AMD64", "x86_64-pc-windows-msvc"),
            "win32-arm64": (0xAA64, "ARM64", "aarch64-pc-windows-msvc")}


def pe_machine(image):
    if len(image) < 64 or image[:2] != b"MZ":
        raise ValueError("invalid PE image")
    offset = int.from_bytes(image[60:64], "little")
    if offset < 64 or offset + 26 > len(image) or image[offset:offset + 4] != b"PE\0\0":
        raise ValueError("invalid PE header")
    flags = int.from_bytes(image[offset + 22:offset + 24], "little")
    optional_size = int.from_bytes(image[offset + 20:offset + 22], "little")
    if (not flags & 2 or flags & 0x2000 or optional_size < 112
            or offset + 24 + optional_size > len(image) or image[offset + 24:offset + 26] != b"\x0b\x02"):
        raise ValueError("not a 64-bit executable")
    return int.from_bytes(image[offset + 4:offset + 6], "little")


def native_process_machine():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetCurrentProcess.restype = ctypes.c_void_p
    probe = kernel.IsWow64Process2
    probe.argtypes = (ctypes.c_void_p, ctypes.POINTER(ctypes.c_ushort), ctypes.POINTER(ctypes.c_ushort))
    probe.restype = ctypes.c_int
    process, native = ctypes.c_ushort(), ctypes.c_ushort()
    if not probe(kernel.GetCurrentProcess(), ctypes.byref(process), ctypes.byref(native)):
        raise ctypes.WinError(ctypes.get_last_error())
    return process.value, native.value


def verify(target):
    if target not in MACHINES or os.name != "nt" or platform.system() != "Windows":
        raise ValueError("native Windows host required")
    machine, label, triple = MACHINES[target]
    if platform.machine().upper() != label or native_process_machine() != (0, machine):
        raise ValueError("emulated or mismatched host")
    if pe_machine(Path(sys.executable).read_bytes()) != machine:
        raise ValueError("foreign interpreter image")
    selected = subprocess.run(["rustup", "which", "rustc"], capture_output=True, text=True,
                              check=True, timeout=20).stdout.strip()
    compiler = Path(selected)
    if not compiler.is_absolute() or pe_machine(compiler.read_bytes()) != machine:
        raise ValueError("foreign compiler image")
    result = subprocess.run([str(compiler), "-vV"], capture_output=True, text=True, check=True, timeout=20)
    hosts = re.findall(r"^host: (\S+)$", result.stdout, re.MULTILINE)
    if hosts != [triple]:
        raise ValueError("foreign compiler host")
    return {"target": target, "processMachine": 0, "nativeMachine": machine, "rustHost": triple}


if __name__ == "__main__":
    import json
    if len(sys.argv) != 2:
        raise SystemExit("expected native target")
    print(json.dumps(verify(sys.argv[1])))
