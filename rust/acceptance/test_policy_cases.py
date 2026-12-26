"""A zero exit or an ignored test is not positive terminal policy evidence."""
import json
import subprocess
import unittest
from unittest.mock import patch

import run


class PolicyCases(unittest.TestCase):
    def test_exact_selection(self):
        calls = {}
        with patch.object(run, "exact_case") as case, patch.object(run, "isolation_readback") as http:
            run.policy_cases(lambda name, fn: calls.setdefault(name, fn()))
        http.assert_called_once_with()
        self.assertEqual(len(calls), 9)
        self.assertEqual(len(case.call_args_list), 8)
        self.assertEqual([c.args for c in case.call_args_list if c.kwargs["ignored"]],
                         [("core", "terminal", "catalog_echo_terminal")])

    def test_network_case_requires_real_named_pass(self):
        name = "catalog_echo_terminal"
        passed = f"test {name} ... ok"
        for text in ("", "running 0 tests", "test other ... ok", f"test {name} ... ignored",
                     passed + "\n" + passed):
            with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 0, text)) as run_case:
                with self.assertRaises(RuntimeError):
                    run.exact_case("core", "terminal", name, ignored=True)
                self.assertIn("--ignored", run_case.call_args.args[0])
                self.assertIn("--exact", run_case.call_args.args[0])

    def test_policy_requires_complete_exact_receipt(self):
        good = dict(policies=19, readbacks=38, closed=True)
        raw = json.dumps(good).encode()

        def trial(data, code=0):
            with patch.object(run.suite_receipts, "collect_receipt",
                              side_effect=lambda args, root, assess: assess(data, code)):
                return run.isolation_readback()

        self.assertEqual(trial(raw), good)
        for data in [b"{}", b"[]", b"\xff", raw[:-1] + b',"closed":true}',
                     *(json.dumps(good | delta).encode() for delta in (
                         dict(closed=1), dict(closed=False), dict(readbacks=37),
                         dict(policies=19.0), dict(private=True)))]:
            with self.assertRaises(ValueError):
                trial(data)
        with self.assertRaises(ValueError):
            trial(raw, 1)
        with patch.object(run.suite_receipts, "collect_receipt", return_value={"ok": False}):
            with self.assertRaises(ValueError):
                run.isolation_readback()
