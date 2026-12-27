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
        expected = [
            ("lifecycle", "declared_setup_orders_checks_outputs_and_refuses_unbound_inputs"),
            ("lifecycle", "selected_setup_advances_owned_tasks_and_stops_between_effects"),
            ("lifecycle", "unsupported_launch_requirements_block_before_dependency_effects"),
            ("lifecycle", "isolation_is_checked_before_dependency_launch"),
            ("lifecycle", "isolation_refusal_keeps_live_restart_target_and_dependency"),
            ("lifecycle", "owned_slow_http_rolls_back_on_exit_and_trickle"),
            ("lifecycle", "ordered_readiness_honors_required_retries_and_rolls_back_owned_children"),
            ("terminal", "handle_is_bound_to_one_launch"),
            ("terminal", "rejects_incompatible_terminal_before_launch"),
            ("terminal", "supervisor_loss_reacquires_pty_without_adopting_pid"),
            ("terminal", "catalog_echo_terminal"),
        ]
        self.assertEqual(set(calls), {"isolation-readback", *("policy-" + n for _, n in expected)})
        self.assertCountEqual([c.args for c in case.call_args_list],
                              [("core", suite, name) for suite, name in expected])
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
