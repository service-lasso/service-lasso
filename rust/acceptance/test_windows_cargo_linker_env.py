"""Unrelated runner environment values never enter generated children."""
from pathlib import Path
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import stat

import windows_cargo_linker_env as env


class Environment(unittest.TestCase):
    def test_allowlist_and_fresh_directories(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            value = env.build({'PATH': 'tool-path', 'SystemRoot': 'system', 'GITHUB_TOKEN': 'sentinel',
                               'UNRELATED_SECRET': 'sentinel', 'RUSTFLAGS': 'sentinel', 'CARGO_HOME': 'sentinel'},
                              root, root / 'compiler.exe')
            self.assertNotIn('sentinel', value.values())
            self.assertEqual(value['PATH'], 'tool-path')
            for name in ('HOME', 'TEMP', 'APPDATA', 'CARGO_HOME'):
                self.assertTrue(Path(value[name]).is_dir())
                self.assertEqual(Path(value[name]).parent, root)

    def test_duplicate_case_or_missing_platform_refuses(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with self.assertRaises(ValueError): env.build({'PATH': 'a', 'Path': 'b', 'SystemRoot': 'c'}, root, root / 'rustc')
            with self.assertRaises(ValueError): env.build({'PATH': 'a'}, root, root / 'rustc')

    def test_ancestor_configuration_is_refused(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            fixture = root / 'fixture'
            fixture.mkdir()
            (root / '.cargo').mkdir()
            (root / '.cargo' / 'config.toml').write_text('[build]\n')
            with self.assertRaises(ValueError): env.verify_ancestors(fixture)

    def test_unknown_or_redirected_cargo_directory_refuses(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            fixture = root / 'fixture'
            fixture.mkdir()
            original = Path.lstat
            for outcome in (PermissionError('private'), SimpleNamespace(st_mode=stat.S_IFLNK, st_file_attributes=0),
                            SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0x400)):
                def observe(path):
                    if path == root / '.cargo':
                        if isinstance(outcome, BaseException): raise outcome
                        return outcome
                    return original(path)
                with patch.object(Path, 'lstat', observe):
                    with self.assertRaises(ValueError): env.verify_ancestors(fixture)

    def test_unreadable_config_is_not_absent(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            fixture = root / 'fixture'
            fixture.mkdir()
            directory = root / '.cargo'
            directory.mkdir()
            original = Path.lstat
            def observe(path):
                if path == directory / 'config': raise PermissionError('private')
                return original(path)
            with patch.object(Path, 'lstat', observe):
                with self.assertRaises(ValueError): env.verify_ancestors(fixture)


if __name__ == '__main__': unittest.main()
