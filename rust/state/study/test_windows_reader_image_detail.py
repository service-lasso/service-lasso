from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_image_detail as detail

class Image:
    fail = None
    def __init__(self, *_):
        if self.fail == 'hold': raise ValueError('private')
    def verify(self):
        if self.fail == 'verify': raise ValueError('private')
    def close(self):
        if self.fail == 'close': raise ValueError('private')

class Detail(unittest.TestCase):
    def test_success_and_each_held_failure_are_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'fixture.exe'; path.write_bytes(b'generated')
            record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
            original = Path.open
            with patch.object(detail.base.bound, 'valid', return_value=True):
                for fail in (None, 'hold', 'verify', 'close'):
                    Image.fail = fail
                    result = detail.run(record, path, Image, 'arm64')
                    self.assertTrue(detail.valid(result), result)
                    self.assertEqual(result['stage']['read'], 'returned')
                    self.assertEqual(result['bytesClass'], 'within-limit')
                    if fail:
                        self.assertEqual(result['outcome'], 'unavailable')
                        self.assertEqual(result['stage'][fail], 'raised')
                    else:
                        self.assertEqual(result['outcome'], 'built')
                    self.assertIs(Path.open, original)

    def test_empty_over_limit_and_invalid_receipt(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'fixture.exe'
            record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
            with patch.object(detail.base.bound, 'valid', return_value=True), patch.object(detail.base, 'MAX_IMAGE', 4):
                for raw, kind in ((b'', 'empty'), (b'12345', 'over-limit')):
                    path.write_bytes(raw)
                    result = detail.run(record, path, Image, 'arm64')
                    self.assertEqual(result['bytesClass'], kind)
                    self.assertEqual(result['stage']['hold'], 'not-entered')
                    self.assertTrue(detail.valid(result))
            with patch.object(detail.base.bound, 'valid', return_value=False):
                result = detail.run(record, path, Image, 'arm64')
                self.assertEqual(result, detail.unavailable())

    def test_malformed_combinations_refuse(self):
        row = detail.unavailable(); row['stage']['hold'] = 'returned'
        self.assertFalse(detail.valid(row))
        row = detail.unavailable(); row['stage']['read'] = 'entered'
        self.assertFalse(detail.valid(row))

if __name__ == '__main__': unittest.main()
