"""Generated Cargo source and dependency lock remain exact and exclusive."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import windows_cargo_linker_fixture as fixture

ROOT=Path(__file__).resolve().parents[2]


class Fixture(unittest.TestCase):
    def test_generated_files_are_exact_and_exclusive(self):
        core_lock=(ROOT/'rust/launcher/Cargo.lock').read_bytes()
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)/'fixture'
            hashes=fixture.create(root,core_lock)
            self.assertEqual(set(hashes),{'Cargo.toml','Cargo.lock','build.rs','helper.c','src/main.rs'})
            self.assertEqual((root/'Cargo.lock').read_bytes(),fixture.LOCK)
            self.assertEqual((root/'helper.c').read_bytes(),fixture.C_SOURCE)
            with self.assertRaises(ValueError):fixture.create(root,core_lock)

    def test_dependency_versions_and_checksums_are_bound(self):
        core_lock=(ROOT/'rust/launcher/Cargo.lock').read_bytes()
        self.assertEqual(len(fixture.validate_lock(core_lock)),64)
        self.assertIn(b'cc = "=1.15.0"',fixture.MANIFEST.replace(b'cc=',b'cc = '))
        self.assertIn(b'ring="=0.17.14"',fixture.MANIFEST)
        with patch.object(fixture,'LOCK',fixture.LOCK.replace(b'version = "1.15.0"',b'version = "1.15.1"',1)):
            with self.assertRaises(ValueError):fixture.validate_lock(core_lock)
        with patch.object(fixture,'LOCK',fixture.LOCK.replace(b'6bcc41d6',b'00000000',1)):
            with self.assertRaises(ValueError):fixture.validate_lock(core_lock)
        with self.assertRaises(ValueError):fixture.packages(b'[[package]]\nname="x"\nversion="1"\n[[package]]\nname="x"\nversion="1"\n')


if __name__ == '__main__': unittest.main()
