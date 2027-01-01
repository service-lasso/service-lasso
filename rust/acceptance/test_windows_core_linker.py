"""Portable ARM linker selection and fail-closed receipt controls."""
from contextlib import ExitStack
from pathlib import Path
import json
import hashlib
import os
import runpy
import tempfile
import unittest
from unittest.mock import patch

import windows_core_linker as linker

SOURCE, CORE, COMMIT = 'a' * 40, 'b' * 40, 'c' * 40
COMPILER, LLD = 'd' * 64, 'e' * 64


def row():
    return dict(scope='arm64-requested-core-linker', host='win32-arm64', testSourceRevision=SOURCE,
                coreRevision=CORE, runId='123', runAttempt='1', compilerSha256=COMPILER,
                sourceLinkerSha256=LLD, copiedLinkerSha256=LLD, compilerRelease='1.99.0',
                compilerCommit=COMMIT, linkerVersion='23.1.1')


class CoreLinker(unittest.TestCase):
    def test_closed_receipt_and_refusals(self):
        self.assertEqual(linker.validate(row(), SOURCE, CORE, '123', '1'), row())
        for key, value in (('scope', 'private'), ('host', 'win32-x64'), ('testSourceRevision', CORE),
                           ('coreRevision', SOURCE), ('runId', '01'), ('runAttempt', 1),
                           ('compilerSha256', 'private'), ('copiedLinkerSha256', COMPILER),
                           ('compilerRelease', 'private path'), ('linkerVersion', 'private path')):
            bad = dict(row(), **{key: value})
            with self.assertRaises(ValueError): linker.validate(bad, SOURCE, CORE, '123', '1')
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'receipt.json'
            raw = linker.write(path, row())
            self.assertEqual(json.loads(raw), row()); self.assertEqual(path.read_bytes(), raw)
            with self.assertRaises(FileExistsError): linker.write(path, row())

    def test_selection_replaces_only_requested_keys_and_closes(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); compiler = root / 'rustc.exe'; events = []
            class Tools:
                def close(self): events.append('tools-close')
            class Copy:
                def __init__(self, root, host, provenance, runner, cwd, env):
                    self.path = root / 'lld-link.exe'; self.sha256 = LLD; events.append('copy-open')
                def verify(self): events.append('verify')
                def close(self): events.append('copy-close')
            provenance = dict(compilerSha=COMPILER, linkerSha=LLD, release='1.99.0', commit=COMMIT,
                              linkerVersion='23.1.1', compilerBytes=b'compiler')
            env = {'PATH':'fixed', 'rustc':'old', linker.ENV_KEY.lower():'old'}
            inherited = dict(TEST_SOURCE_SHA=SOURCE, GITHUB_RUN_ID='123', GITHUB_RUN_ATTEMPT='1')
            with patch.dict(os.environ, inherited), patch.object(linker.subprocess, 'check_output', return_value=str(compiler)), \
                 patch.object(linker.windows_linker_provenance, 'acquire', return_value=(Tools(), provenance)), \
                 patch.object(linker.windows_linker_provenance, 'file_bytes', return_value=b'compiler') as read_compiler, \
                 patch.object(linker.windows_cargo_linker_copy, 'Copy', Copy):
                selection = linker.Selection(root / 'copy', root, env, CORE)
                self.assertEqual(selection.env['RUSTC'], str(compiler))
                self.assertEqual(selection.env[linker.ENV_KEY], str(root / 'copy/lld-link.exe'))
                self.assertNotIn('rustc', selection.env); self.assertNotIn(linker.ENV_KEY.lower(), selection.env)
                self.assertEqual(selection.env['PATH'], 'fixed')
                reused = linker.apply_existing({'PATH':'other', 'rustc':'foreign', linker.ENV_KEY.lower():'foreign'},
                                                'win32-arm64', [selection])
                self.assertEqual(reused['RUSTC'], str(compiler))
                self.assertEqual(reused[linker.ENV_KEY], str(root / 'copy/lld-link.exe'))
                self.assertEqual(reused['PATH'], 'other')
                with self.assertRaises(ValueError): linker.apply_existing({}, 'win32-arm64', [])
                with self.assertRaises(ValueError): linker.apply_existing({}, 'win32-arm64', [selection, selection])
                unchanged = {'PATH':'original'}
                self.assertIs(linker.apply_existing(unchanged, 'win32-x64', []), unchanged)
                selection.verify()
                read_compiler.return_value = b'changed'
                with self.assertRaises(ValueError): selection.verify()
                selection.close()
            self.assertEqual(events[-2:], ['copy-close', 'tools-close'])

    def test_acquisition_failure_closes_previously_held_tools(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); closed = []
            class Tools:
                def close(self): closed.append(True)
            with patch.object(linker.subprocess, 'check_output', return_value=str(root / 'rustc.exe')), \
                 patch.object(linker.windows_linker_provenance, 'acquire', return_value=(Tools(), {'compilerBytes': b'compiler'})), \
                 patch.object(linker.windows_cargo_linker_copy, 'Copy', side_effect=ValueError('private')):
                with self.assertRaises(ValueError): linker.Selection(root / 'copy', root, {}, CORE)
            self.assertEqual(closed, [True])

    def test_final_verifier_rejects_missing_swapped_and_changed_receipt(self):
        verify = runpy.run_path(str(Path(__file__).resolve().parents[2] / 'scripts/verify-windows-installed.py'))['verify_core_linker_artifact']
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); path = root / 'core-linker-provenance.json'
            verify(root, 'win32-x64', SOURCE, CORE, '123', '1', None)
            with self.assertRaises(FileNotFoundError): verify(root, 'win32-arm64', SOURCE, CORE, '123', '1', '0' * 64)
            raw = linker.write(path, row()); digest = hashlib.sha256(raw).hexdigest()
            verify(root, 'win32-arm64', SOURCE, CORE, '123', '1', digest)
            with self.assertRaises(ValueError): verify(root, 'win32-arm64', SOURCE, CORE, '124', '1', digest)
            changed = dict(row(), compilerSha256='f' * 64); path.write_text(json.dumps(changed))
            with self.assertRaises(ValueError): verify(root, 'win32-arm64', SOURCE, CORE, '123', '1', digest)
            path.write_text('{"scope":"private"}')
            with self.assertRaises(ValueError): verify(root, 'win32-arm64', SOURCE, CORE, '123', '1', digest)


if __name__ == '__main__': unittest.main()
