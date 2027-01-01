import hashlib
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_lld_copy as copy


class Chain:
    def __init__(self, paths): self.closed = False; self.paths = paths
    def verify(self):
        if self.closed: raise ValueError('closed')
    def close(self): self.closed = True


class Image:
    rows = []
    def __init__(self, path, machine):
        self.path = path; self.closed = False; self.data = b'native-image'
        if len(Image.rows) % 2:
            self.data = Path(path).read_bytes()
            st = os.stat(path)
            identity = (st.st_dev, st.st_ino)
        else:
            identity = (901, 902)
        self.identity = (*identity, 0, 1, len(self.data), 0, 0)
        self.digest = hashlib.sha256(self.data).hexdigest()
        Image.rows.append(self)
    def verify(self):
        if self.closed: raise ValueError('closed')
    def _bytes(self, size): return self.data
    def close(self): self.closed = True


def writer_identity(stream):
    st = os.fstat(stream.fileno())
    return (st.st_dev, st.st_ino)


class LldCopy(unittest.TestCase):
    def setUp(self): Image.rows = []
    def test_exclusive_copy_is_held_verified_and_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            stack, path, digest, verify = copy.copy_linker(r'C:\\rust\\bin', temp, Chain, Image, writer_identity)
            self.assertEqual(path.read_bytes(), b'native-image')
            self.assertEqual(digest, hashlib.sha256(b'native-image').hexdigest())
            self.assertTrue(all(not row.closed for row in Image.rows))
            verify()
            with self.assertRaises(ValueError):
                copy.copy_linker(r'C:\\rust\\bin', temp, Chain, Image, writer_identity)
            stack.close()
            self.assertTrue(all(row.closed for row in Image.rows))

    def test_refuses_writer_identity_mismatch_and_closes_both(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaises(ValueError):
                copy.copy_linker(r'C:\\rust\\bin', temp, Chain, Image, lambda _: (0, 0))
            self.assertTrue(all(row.closed for row in Image.rows))

    def test_refuses_changed_source_and_closes(self):
        with tempfile.TemporaryDirectory() as temp:
            with patch.object(Image, '_bytes', return_value=b'other'):
                with self.assertRaises(ValueError):
                    copy.copy_linker(r'C:\\rust\\bin', temp, Chain, Image, writer_identity)
            self.assertTrue(all(row.closed for row in Image.rows))

    def test_refuses_relative_rust_root_before_creation(self):
        with tempfile.TemporaryDirectory() as temp:
            with self.assertRaises(ValueError):
                copy.copy_linker('relative', temp, Chain, Image, writer_identity)
            self.assertFalse((Path(temp) / 'rl5-held-lld').exists())


if __name__ == '__main__': unittest.main()
