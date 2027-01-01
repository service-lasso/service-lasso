import unittest
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_lld_bound as control

ARGS = ('source', 'target', 'build', '/rust/bin/cargo', '0' * 64, 'home', 'scratch')

class Stack:
    def __init__(self, fail=False): self.closed = False; self.fail = fail
    def close(self):
        self.closed = True
        if self.fail: raise ValueError('private')

class Bound(unittest.TestCase):
    def test_real_outer_process_exit_matches_closed_result(self):
        script = """
import json, runpy, subprocess, sys
from types import SimpleNamespace
import windows_reader_lld_bound as c
kind = sys.argv[1]
row = c.unavailable()
if kind == 'built':
    row.update(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy', requestedLinkerDigest='a'*64, selectedInputs='held-and-rechecked', prerequisiteStage='complete', toolDigests={key:'a'*64 for key in ('compiler','linker','rustc','vcArchive','umArchive','ucrtArchive','cargo')})
subprocess.run = lambda *a, **k: SimpleNamespace(stdout=json.dumps(row).encode(), returncode=0 if kind == 'built' else 1)
sys.argv = ['control'] + sum((['--' + n, 'x'] for n in ('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch','rust-digest')), [])
del sys.modules['windows_reader_lld_bound']
runpy.run_module('windows_reader_lld_bound', run_name='__main__')
"""
        for name, code in (('built', 0), ('unavailable', 1)):
            result = subprocess.run([sys.executable, '-B', '-c', script, name], capture_output=True, text=True, cwd=Path(__file__).resolve().parent)
            self.assertEqual(result.returncode, code, result.stderr)
            self.assertEqual(result.stderr, '')
            self.assertIn('service-lasso.reader-lld-bound.v1', result.stdout)

    def test_setting_is_added_only_during_build_and_restored(self):
        seen = []
        helper = SimpleNamespace(msvc_environment=lambda: {'PATH': 'fixed'})
        original = lambda: seen.append(helper.msvc_environment())
        helper.build = original
        stack = Stack(); calls = []
        def verify(): calls.append('verify')
        def trial(*_):
            helper.build()
            return control.base.unavailable()
        with patch.object(control.copy, 'copy_linker', return_value=(stack, '/held/lld-link.exe', 'a' * 64, verify)), patch.object(control.base, 'run', side_effect=trial):
            result = control.run(helper, ARGS, None, None, None, None, None, None, None, None, None, None, None)
        self.assertEqual(seen, [{'PATH': 'fixed', control.LINKER: '/held/lld-link.exe'}])
        self.assertIs(helper.build, original)
        self.assertEqual(helper.msvc_environment(), {'PATH': 'fixed'})
        self.assertEqual(calls, ['verify', 'verify'])
        self.assertTrue(stack.closed)
        self.assertTrue(control.valid(result))
        self.assertEqual(result['requestedLinker'], 'held-copy')

    def test_verify_and_close_failures_refuse(self):
        for where in ('before', 'after', 'close'):
            helper = SimpleNamespace(build=lambda: None)
            original = helper.build; stack = Stack(where == 'close'); seen = []
            def verify():
                seen.append(1)
                if (where == 'before' and len(seen) == 1) or (where == 'after' and len(seen) == 2): raise ValueError('private')
            with patch.object(control.copy, 'copy_linker', return_value=(stack, '/held/lld-link.exe', 'a' * 64, verify)), patch.object(control.base, 'run', return_value=control.base.unavailable()):
                result = control.run(helper, ARGS, None, None, None, None, None, None, None, None, None, None, None)
            self.assertEqual(result, control.unavailable())
            self.assertTrue(stack.closed)
            self.assertIs(helper.build, original)

    def test_foreign_linker_setting_is_refused(self):
        helper = SimpleNamespace(msvc_environment=lambda: {control.LINKER.lower(): 'foreign'})
        helper.build = lambda: helper.msvc_environment()
        stack = Stack()
        def trial(*_):
            with self.assertRaises(ValueError): helper.build()
            return control.base.unavailable()
        with patch.object(control.copy, 'copy_linker', return_value=(stack, '/held/lld-link.exe', 'a' * 64, lambda: None)), patch.object(control.base, 'run', side_effect=trial):
            result = control.run(helper, ARGS, None, None, None, None, None, None, None, None, None, None, None)
        self.assertTrue(stack.closed)
        self.assertTrue(control.valid(result))

if __name__ == '__main__': unittest.main()
