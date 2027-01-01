"""Generated native archive proof rejects absent and ambiguous object matches."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import windows_cargo_linker_artifacts as artifacts
from test_windows_cargo_linker_coff import archive, obj


class Artifacts(unittest.TestCase):
    def test_exact_native_member(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            out = root / 'release/build/native_archive_observation-abc/out'
            out.mkdir(parents=True)
            member = obj(0x8664)
            (out / 'generated_probe.lib').write_bytes(archive(member))
            (out / 'helper.o').write_bytes(member)
            row = artifacts.inspect(root, 'win32-x64')
            self.assertTrue(row['objectInArchive'])
            self.assertTrue(artifacts.inspect(root, 'win32-x64', out)['objectInArchive'])
            with self.assertRaises(artifacts.ArtifactFailure): artifacts.inspect(root / 'other', 'win32-x64', out)
            with self.assertRaises(ValueError): artifacts.inspect(root, 'win32-arm64')
            (out / 'duplicate.o').write_bytes(member)
            with self.assertRaises(ValueError): artifacts.inspect(root, 'win32-x64')

    def test_missing_archive_is_unavailable(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(Path(temp), 'win32-x64')
            self.assertEqual(caught.exception.stage, 'archive-discovery')
            self.assertEqual(caught.exception.archive_glob, 'unavailable')
            root = Path(temp)
            for name in ('first', 'second'):
                out = root / ('release/build/native_archive_observation-' + name + '/out')
                out.mkdir(parents=True); (out / 'generated_probe.lib').touch()
            with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
            self.assertEqual(caught.exception.archive_glob, 'multiple')
            with patch.object(Path, 'glob', side_effect=OSError('private')):
                with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
            self.assertEqual(caught.exception.archive_glob, 'unavailable')

    def test_aggregate_input_limit_refuses_before_parsing(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            out = root / 'release/build/native_archive_observation-abc/out'
            out.mkdir(parents=True)
            for name in ('generated_probe.lib', 'one.o', 'two.o'):
                (out / name).write_bytes(b'x')
            with patch.object(artifacts, 'read_bounded', return_value=b'x' * (16 * 1024 * 1024)):
                with patch.object(artifacts, 'inspect_archive') as parser:
                    with self.assertRaises(ValueError): artifacts.inspect(root, 'win32-x64')
                    parser.assert_not_called()

    def test_closed_failure_boundaries(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            out = root / 'release/build/native_archive_observation-abc/out'
            out.mkdir(parents=True)
            member = obj(0x8664)
            (out / 'generated_probe.lib').write_bytes(archive(member))
            (out / 'helper.o').write_bytes(member)
            for target, outcome, stage in (
                ('hold_directory_chain', ValueError('private'), 'directory-hold'),
                ('HeldPath', ValueError('private'), 'file-hold'),
                ('read_bounded', ValueError('private'), 'archive-read'),
                ('inspect_archive', ValueError('private'), 'member-match'),
            ):
                with patch.object(artifacts, target, side_effect=outcome):
                    with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
                self.assertEqual(caught.exception.stage, stage)
            original = artifacts.read_bounded
            count = []
            def fail_second(path):
                count.append(path)
                if len(count) == 2: raise ValueError('private')
                return original(path)
            with patch.object(artifacts, 'read_bounded', side_effect=fail_second):
                with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
            self.assertEqual(caught.exception.stage, 'object-read')
            with patch.object(artifacts.HeldPath, 'verify', side_effect=ValueError('private')):
                with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
            self.assertEqual(caught.exception.stage, 'recheck')
            close = artifacts.ExitStack.__exit__
            def fail_close(stack, *args):
                close(stack, *args)
                raise ValueError('private')
            with patch.object(artifacts.ExitStack, '__exit__', fail_close):
                with self.assertRaises(artifacts.ArtifactFailure) as caught: artifacts.inspect(root, 'win32-x64')
            self.assertEqual(caught.exception.stage, 'handle-close')


if __name__ == '__main__': unittest.main()
