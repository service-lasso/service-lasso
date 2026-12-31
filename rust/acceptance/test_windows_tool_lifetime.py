"""Portable lifetime state-machine controls; native observation remains separate."""
import importlib
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

from windows_tool_lifetime_receipt import validate


class ToolLifetime(unittest.TestCase):
    def test_natural_exit_is_not_abort_and_generated_output_is_not_executed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); compiler = root / "rustc.exe"; compiler.write_bytes(b"compiler")
            state = {"poll": 0, "abort": 0}; launched = []
            class Process:
                pid = 7
                def poll(self):
                    state["poll"] += 1
                    return None if state["poll"] == 1 else 0
            class Job:
                def __init__(self, argv, **kwargs):
                    launched.append(argv[0]); self.process = Process()
                    Path(argv[argv.index("-o") + 1]).write_bytes(b"generated-pe")
                def active(self): return 0
                def wait_empty(self, handles, timeout): self.handles = handles
                def close(self): pass
                def abort(self, handles): state["abort"] += 1
            class Root:
                def __init__(self, *args): pass
                def exited(self, timeout): return state["poll"] >= 2
                def close(self): pass
            class Member:
                handle = 11
                def exited(self, timeout): return state["poll"] >= 2
                def close(self): pass
            def observe(job):
                return [Member()], dict(state="complete", count="one", basenameClasses=["vctip"])
            modules = {"windows_owned_job": types.SimpleNamespace(OwnedJob=Job),
                       "windows_owned_members": types.SimpleNamespace(observe=observe,
                           image=lambda handle: r"C:\fixture\vctip.exe", member=lambda handle, job: True),
                       "windows_process_handles": types.SimpleNamespace(Held=Root)}
            with patch.dict(sys.modules, modules):
                sys.modules.pop("windows_tool_lifetime", None)
                module = importlib.import_module("windows_tool_lifetime")
                with patch.object(module.inputs, "native"):
                    row = module.run("win32-x64", compiler, root, "a"*40, "123", "1")
                validate(row)
                self.assertTrue(row["naturalJobExit"])
                self.assertEqual(row["cleanup"], "natural-empty")
                self.assertFalse(row["cDependencyExercised"])
                self.assertEqual(state["abort"], 0)
                self.assertEqual(launched, [str(compiler)])
                self.assertEqual(row["fixtureDisposition"], "removed")
                sys.modules.pop("windows_tool_lifetime", None)

    def test_timeout_never_counts_abort_as_natural_exit(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); compiler = root / "rustc.exe"; compiler.write_bytes(b"compiler")
            state = {"abort": 0}
            class Process:
                pid = 7
                def poll(self): return 0
            class Job:
                def __init__(self, argv, **kwargs):
                    self.process = Process(); Path(argv[argv.index("-o") + 1]).write_bytes(b"generated-pe")
                def active(self): return 1
                def abort(self, handles):
                    self.handles = handles; state["abort"] += 1
            class Root:
                def __init__(self, *args): pass
                def exited(self, timeout): return True
                def close(self): pass
            class Member:
                handle = 11
                def exited(self, timeout): return False
                def close(self): pass
            modules = {"windows_owned_job": types.SimpleNamespace(OwnedJob=Job),
                       "windows_owned_members": types.SimpleNamespace(
                           observe=lambda job: ([Member()], dict(state="complete", count="one", basenameClasses=["vctip"])),
                           image=lambda handle: r"C:\fixture\vctip.exe", member=lambda handle, job: True),
                       "windows_process_handles": types.SimpleNamespace(Held=Root)}
            with patch.dict(sys.modules, modules):
                sys.modules.pop("windows_tool_lifetime", None)
                module = importlib.import_module("windows_tool_lifetime")
                with patch.object(module.inputs, "native"), \
                     patch.object(module.time, "monotonic", side_effect=[0, 0, 121, 121]):
                    row = module.run("win32-x64", compiler, root, "a"*40, "123", "1")
                validate(row)
                self.assertFalse(row["naturalJobExit"])
                self.assertEqual(row["cleanup"], "abort-verified")
                self.assertEqual(row["failure"], "natural-timeout")
                self.assertEqual(state["abort"], 1)
                sys.modules.pop("windows_tool_lifetime", None)


if __name__ == "__main__":
    unittest.main()
