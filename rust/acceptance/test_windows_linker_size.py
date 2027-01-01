import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
import windows_linker_size as size


class TestSize(unittest.TestCase):
    def test_boundaries(self):
        mib = 1024 * 1024
        for value, expected in [(0, 'at-most-64-mib'), (64*mib, 'at-most-64-mib'),
                                (64*mib+1, 'over-64-to-128-mib'), (128*mib, 'over-64-to-128-mib'),
                                (128*mib+1, 'over-128-to-256-mib'), (256*mib, 'over-128-to-256-mib'),
                                (256*mib+1, 'over-256-mib')]:
            self.assertEqual(size.category(value), expected)
        for value in (-1, True, None, 1.5):
            with self.assertRaises(ValueError): size.category(value)

    def test_receipt_is_closed_and_exclusive(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / 'receipt.json'
            args = ('win32-x64', 'a'*40, '123', '1', 'over-64-to-128-mib')
            size.write(path, *args)
            self.assertNotIn(root, path.read_text())
            with self.assertRaises(FileExistsError): size.write(path, *args)
            with self.assertRaises(ValueError): size.write(Path(root) / 'bad', *args[:-1], 'at-most-64-mib')

    def test_held_identity_checked_around_metadata(self):
        held = Mock(directory=False, handle=123)
        held.kernel.GetFileSizeEx.side_effect = lambda handle, result: setattr(result._obj, "value", 65 * 1024 * 1024) or 1
        with patch.object(size.os, "name", "nt"):
            self.assertEqual(size.measure(held), "over-64-to-128-mib")
        self.assertEqual(held.verify.call_count, 2)
        held.verify.reset_mock(side_effect=True)
        held.verify.side_effect = [None, ValueError("changed identity")]
        with patch.object(size.os, "name", "nt"), self.assertRaises(ValueError):
            size.measure(held)

    def test_non_windows_unavailable(self):
        with patch.object(size.os, 'name', 'posix'):
            with self.assertRaises(ValueError): size.measure(object())


if __name__ == '__main__': unittest.main()
