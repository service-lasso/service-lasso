"""Verify the native, wheel-pinned ConPTY harness; this does not run a product."""
import hashlib
import importlib.metadata
import inspect
import json
from pathlib import Path
import runpy
import sys

import winpty._winpty as extension
from winpty.ptyprocess import PtyProcess

TARGETS = {"win32-x64": (0x8664, "2fa5c446af63b25da7a1b638b992bbfa5d93e94a0817a63ffc209cbfefbda05c"),
           "win32-arm64": (0xAA64, "2b0927d6bec7c20e55bc7ee6c24788722b490b2d79b24210291e42e46aab8c03")}
SOURCE = "52a9ab4b0e8de72d775a96587982530f9e70e009ab89d11faf703093eb1c8988"


def verify(target):
    if target not in TARGETS or sys.implementation.cache_tag != "cpython-313":
        raise ValueError("ConPTY interpreter ABI")
    machine, expected = TARGETS[target]
    host = runpy.run_path(str(Path(__file__).with_name("installed-windows-host.py")))["verify"](target)
    if importlib.metadata.version("pywinpty") != "3.0.5":
        raise ValueError("ConPTY version")
    source = Path(inspect.getfile(PtyProcess)).read_bytes()
    image = Path(extension.__file__).read_bytes()
    if hashlib.sha256(source).hexdigest() != SOURCE or hashlib.sha256(image).hexdigest() != expected:
        raise ValueError("ConPTY module identity")
    if len(image) < 64 or image[:2] != b"MZ":
        raise ValueError("ConPTY module PE")
    offset = int.from_bytes(image[60:64], "little")
    if (offset < 64 or offset + 26 > len(image) or image[offset:offset + 4] != b"PE\0\0"
            or int.from_bytes(image[offset + 4:offset + 6], "little") != machine
            or not int.from_bytes(image[offset + 22:offset + 24], "little") & 0x2000
            or image[offset + 24:offset + 26] != b"\x0b\x02"):
        raise ValueError("foreign ConPTY module")
    return dict(host=host, pythonAbi=sys.implementation.cache_tag, version="3.0.5",
                moduleSha256=expected, adapterSha256=SOURCE)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("expected native target")
    print(json.dumps(verify(sys.argv[1])))
