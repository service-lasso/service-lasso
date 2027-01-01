"""Pure orchestration controls, pending exact review."""
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import run


class RunControls(unittest.TestCase):
    def test_command_applies_exec_boundary_and_discards_output(self):
        with patch.object(run.subprocess, 'run') as child:
            run.command(['fixture'], Path('/'), {}, Path('/unused'))
        options = child.call_args.kwargs
        self.assertIs(options['preexec_fn'], run.network.drop_exec_privileges)
        self.assertEqual(options['stdout'], run.subprocess.DEVNULL)
        self.assertEqual(options['stderr'], run.subprocess.DEVNULL)
        self.assertTrue(options['check'])

    def test_source_checks_apply_exec_boundary(self):
        with patch.object(run.subprocess, 'check_output', side_effect=['a'*40+'\n', '']) as child:
            run.exact_source(Path('/'), 'a'*40)
        self.assertEqual(len(child.call_args_list), 2)
        for call in child.call_args_list:
            self.assertIs(call.kwargs['preexec_fn'], run.network.drop_exec_privileges)

    def test_namespace_failure_returns_closed_unavailable(self):
        with patch.object(run.sys, 'argv', ['run', '--core','/', '--tui','/', '--temp','/']), \
             patch.object(run.containment, 'run_init', side_effect=OSError('private')), \
             patch('builtins.print') as output:
            self.assertEqual(run.main(), 1)
        self.assertNotIn('private', output.call_args.args[0])
        self.assertIn('unavailable', output.call_args.args[0])


if __name__ == '__main__': unittest.main()
