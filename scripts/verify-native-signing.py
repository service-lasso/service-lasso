"""Verify native test-only signing module bytes and ABI on Windows."""
import hashlib
import importlib.metadata
import json
from pathlib import Path
import runpy
import sys

import _cffi_backend
import cryptography.hazmat.bindings._rust as rust_binding

PINS = {
    "win32-x64": (0x8664, "2ae1a27cbab160132751b03aea62b83a397ba1c050e17e786204c1061dc3468b",
                  "d5b09da2e726b4e90cf0edad5d2a0ec52f369dfd060e14d3807a32b2205031fa"),
    "win32-arm64": (0xAA64, "2da074ec09335e067517615e0d13d759dc7f3531b2e1312ed3cd96afdecabfbb",
                    "4947f039e2a054b32b840fb23390dbfd48d2d754518aa3c41ddf84c8df4215c8"),
}


def verify(target):
    if target not in PINS or sys.implementation.cache_tag != "cpython-313":
        raise ValueError("signing test interpreter")
    runpy.run_path(str(Path(__file__).with_name("installed-windows-host.py")))["verify"](target)
    if (importlib.metadata.version("cryptography") != "51.0.1"
            or importlib.metadata.version("cffi") != "2.0.0"
            or importlib.metadata.version("pycparser") != "2.23"):
        raise ValueError("signing test dependency version")
    machine, rust_sha, cffi_sha = PINS[target]
    for module, expected in ((rust_binding, rust_sha), (_cffi_backend, cffi_sha)):
        raw = Path(module.__file__).read_bytes()
        if len(raw) < 64 or hashlib.sha256(raw).hexdigest() != expected or raw[:2] != b"MZ":
            raise ValueError("signing module identity")
        offset = int.from_bytes(raw[60:64], "little")
        if (offset < 64 or offset + 26 > len(raw) or raw[offset:offset + 4] != b"PE\0\0"
                or int.from_bytes(raw[offset + 4:offset + 6], "little") != machine
                or not int.from_bytes(raw[offset + 22:offset + 24], "little") & 0x2000
                or raw[offset + 24:offset + 26] != b"\x0b\x02"):
            raise ValueError("foreign signing module")
    return dict(target=target, cryptography="51.0.1", cffi="2.0.0", pycparser="2.23",
                rustModuleSha256=rust_sha, cffiModuleSha256=cffi_sha)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("expected native target")
    print(json.dumps(verify(sys.argv[1])))
