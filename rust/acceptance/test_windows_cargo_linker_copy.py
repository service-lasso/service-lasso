"""Controls for the generated trial's held, distinct linker copy."""
from contextlib import ExitStack
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import windows_cargo_linker_copy as subject
from windows_signed_cargo_identity import HeldPath


class CopyTests(unittest.TestCase):
    def test_copy_is_distinct_and_revalidated(self):
        with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
            root = Path(temp)
            original = root / 'original.exe'
            original.write_bytes(b'fixture-linker')
            held = stack.enter_context(HeldPath(original, False))
            provenance = dict(handles=[held], linker=original, linkerHandle=held,
                              linkerBytes=b'fixture-linker', linkerVersion='20.1.8')
            def runner(argv, **kwargs):
                self.assertEqual(Path(argv[0]).name, 'lld-link.exe')
                self.assertEqual(argv[1:], ['--version'])
                return b'LLD 20.1.8\n', b''
            with patch.object(subject, 'file_bytes', side_effect=lambda path, host, linker: path.read_bytes()):
                copy = subject.Copy(root / 'copy', 'fixture', provenance, runner, root, {})
                try:
                    self.assertNotEqual(copy.handle.identity, held.identity)
                    copy.verify()
                    with patch.object(subject, 'file_bytes', return_value=b'changed'):
                        with self.assertRaises(ValueError): copy.verify()
                finally:
                    copy.close()

    def test_version_mismatch_and_existing_root_refuse(self):
        with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
            root = Path(temp)
            original = root / 'original.exe'
            original.write_bytes(b'fixture-linker')
            held = stack.enter_context(HeldPath(original, False))
            provenance = dict(handles=[held], linker=original, linkerHandle=held,
                              linkerBytes=b'fixture-linker', linkerVersion='20.1.8')
            with patch.object(subject, 'file_bytes', side_effect=lambda path, host, linker: path.read_bytes()):
                with self.assertRaises(ValueError):
                    subject.Copy(root / 'copy', 'fixture', provenance, lambda *a, **k: (b'LLD 19.0.0\n', b''), root, {})
                with self.assertRaises(ValueError):
                    subject.Copy(root / 'copy', 'fixture', provenance, lambda *a, **k: (b'LLD 20.1.8\n', b''), root, {})


if __name__ == '__main__': unittest.main()
