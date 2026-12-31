"""Portable producer custody sequencing controls; native proof remains separate."""
from contextlib import ExitStack
import hashlib
import json
import os
import ctypes
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import windows_core_builder


class CoreBuilder(unittest.TestCase):
    def test_keeps_exact_component_handles_until_outer_custody_closes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); sources = root / "sources"; (sources / "core").mkdir(parents=True)
            output = root / "output"; output.mkdir()
            revision = "a" * 40; host = "win32-x64"
            components = {name: ("component-" + name).encode() for name in
                          ("lasso-api.exe", "lasso-gateway.exe", "lasso-process-custodian.exe")}
            archive = b"archive"; archive_sha = hashlib.sha256(archive).hexdigest()
            def fake_run(argv, **kwargs):
                directory = output / "core-build-current/x86_64-pc-windows-msvc/release"
                directory.mkdir(parents=True)
                for name, raw in components.items(): (directory / name).write_bytes(raw)
                destination = output / "core"; destination.mkdir(); (destination / "candidate.tar.gz").write_bytes(archive)
                return json.dumps(dict(target=host, version="0.1.0-dev." + revision[:8], sourceRevision=revision,
                                       archive="candidate.tar.gz", sha256=archive_sha)).encode()
            recipe = dict(REVISIONS=dict(core=revision), pin=lambda path: dict(path=str(path),
                                                                             sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
            hashes = {name: hashlib.sha256(raw).hexdigest() for name, raw in components.items()}
            with patch("windows_core_builder.windows_owned_build.run", side_effect=fake_run), \
                 patch("windows_core_builder.inputs.core", return_value=hashes), \
                 patch("windows_core_builder.inputs.files", return_value={name: (raw, 0) for name, raw in components.items()}):
                with ExitStack() as custody:
                    pin, handles = windows_core_builder.build(recipe, sources, output, host, custody)
                    self.assertEqual(pin["sha256"], archive_sha)
                    self.assertTrue(all(held.handle is not None for held in handles))
                    image = output / "core-build-current/x86_64-pc-windows-msvc/release/lasso-api.exe"
                    if os.name == "nt":
                        from ctypes import wintypes
                        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
                        kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD,
                                                     ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
                        kernel.CreateFileW.restype = wintypes.HANDLE
                        kernel.CloseHandle.argtypes = [wintypes.HANDLE]
                        handle = kernel.CreateFileW(str(image), 0xC0000000, 7, None, 3, 0x80, None)
                        error = ctypes.get_last_error()
                        if handle and handle != ctypes.c_void_p(-1).value:
                            kernel.CloseHandle(handle)
                        self.assertEqual(handle, ctypes.c_void_p(-1).value)
                        self.assertEqual(error, 32)
                self.assertTrue(all(held.handle is None for held in handles))
                if os.name == "nt":
                    handle = kernel.CreateFileW(str(image), 0xC0000000, 7, None, 3, 0x80, None)
                    self.assertTrue(handle and handle != ctypes.c_void_p(-1).value)
                    self.assertTrue(kernel.CloseHandle(handle))
                else:
                    with image.open("r+b"):
                        pass


if __name__ == "__main__":
    unittest.main()
