"""Portable member-projection controls; not a native custody claim."""
import importlib
import json
import sys
import types
import unittest
from unittest.mock import patch


class Members(unittest.TestCase):
    def test_owned_members_are_held_and_projected_without_private_names(self):
        exited = [False]; closed = []
        names = {11: r"C:\fixture\cargo.exe", 12: r"C:\private\sensitive-name.exe"}
        def query(handle, cls, pointer, size, returned):
            row = pointer._obj; row.assigned = row.count = 2
            row.pids[0], row.pids[1] = 11, 12
            return True
        def in_job(handle, job, result):
            result._obj.value = 1
            return True
        def image_name(handle, flags, buffer, size):
            self.assertEqual(flags, 0); buffer.value = names[handle]; return True
        def wait(handle, timeout): return 0 if exited[0] else 0x102
        def close(handle): closed.append(handle); return True
        modules = {"windows_owned_job": types.SimpleNamespace(query=query, in_job=in_job),
                   "windows_process_handles": types.SimpleNamespace(open_process=lambda access, inherit, pid: pid,
                       close_handle=close, image_name=image_name, wait=wait, QUERY=1, SYNCHRONIZE=2)}
        with patch.dict(sys.modules, modules):
            sys.modules.pop("windows_owned_members", None)
            module = importlib.import_module("windows_owned_members")
            held, result = module.observe(types.SimpleNamespace(handle=1))
            self.assertEqual(result, dict(state="complete", count="two-to-four", basenameClasses=["cargo", "other"]))
            self.assertNotIn("private", json.dumps(result))
            self.assertTrue(all(not item.exited(0) for item in held))
            exited[0] = True
            self.assertTrue(all(item.exited(0) for item in held))
            for item in held: item.close()
            self.assertEqual(set(closed), {11, 12})
            exited[0] = False
            with patch.object(module, "open_process", side_effect=lambda access, inherit, pid: pid if pid == 11 else 0):
                partial, result = module.observe(types.SimpleNamespace(handle=1))
                self.assertEqual(result, dict(state="partial", count="two-to-four", basenameClasses=["cargo", "unknown"]))
                for item in partial: item.close()
            sys.modules.pop("windows_owned_members", None)


if __name__ == "__main__":
    unittest.main()
