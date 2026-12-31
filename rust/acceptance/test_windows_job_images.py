"""Portable signature and owned-member selection controls; not native proof."""
import ctypes
import importlib
from pathlib import Path
import sys
import tempfile
import threading
import types
import unittest
from unittest.mock import patch


class JobImages(unittest.TestCase):
    def test_observes_only_owned_expected_images_with_native_signature(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); api = root / "lasso-api.exe"; gateway = root / "lasso-gateway.exe"
            api.touch(); gateway.touch()
            paths = {11: str(api), 12: str(gateway)}
            seen = threading.Event(); created = []
            def query(handle, info_class, data, size, returned):
                row = data._obj; row.assigned = row.count = 2
                row.pids[0], row.pids[1] = 11, 12
                return True
            def in_job(process, job, result):
                result._obj.value = 1
                return True
            def image_name(handle, flags, buffer, size):
                self.assertEqual(flags, 0)
                buffer.value = paths[handle]
                return True
            class Held:
                def __init__(self, pid, expected, sha):
                    self.handle = pid; created.append(pid)
                    if len(created) == 2: seen.set()
                def exited(self, timeout): return True
                def close(self): pass
            modules = {"windows_owned_job": types.SimpleNamespace(query=query, in_job=in_job),
                       "windows_process_handles": types.SimpleNamespace(Held=Held, open_process=lambda access, inherit, pid: pid,
                           close_handle=lambda handle: True, image_name=image_name, QUERY=1, SYNCHRONIZE=2)}
            with patch.dict(sys.modules, modules):
                sys.modules.pop("windows_job_images", None)
                module = importlib.import_module("windows_job_images")
                observer = module.Images(types.SimpleNamespace(handle=1), {"api": (api, "a" * 64),
                                                                          "gateway": (gateway, "b" * 64)})
                self.assertTrue(seen.wait(2))
                observer.finish(); observer.close()
                self.assertEqual(set(created), {11, 12})
                sys.modules.pop("windows_job_images", None)


if __name__ == "__main__":
    unittest.main()
