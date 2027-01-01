"""The generated TUI config parent never replaces an occupied leaf."""
from pathlib import Path
import tempfile
import unittest

import windows_tui_config_fixture as fixture


class ConfigFixture(unittest.TestCase):
    def test_exclusive_parent_and_actual_leaf_state(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            parent = fixture.prepare(root)
            self.assertEqual(fixture.leaf_state(parent), 'absent')
            leaf = parent / 'service-lasso-tui'
            leaf.mkdir()
            self.assertEqual(fixture.leaf_state(parent), 'directory')
            with self.assertRaises(FileExistsError): fixture.prepare(root)
            self.assertTrue(leaf.is_dir())

    def test_occupied_file_is_not_a_usable_leaf(self):
        with tempfile.TemporaryDirectory() as temp:
            parent = fixture.prepare(Path(temp))
            leaf = parent / 'service-lasso-tui'
            leaf.write_bytes(b'preserve')
            self.assertEqual(fixture.leaf_state(parent), 'other')
            self.assertEqual(leaf.read_bytes(), b'preserve')


if __name__ == '__main__': unittest.main()
