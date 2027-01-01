import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_held_build_image as control

class Image:
    def __init__(self, path, digest, machine):
        self.path = path; self.digest = digest; self.closed = False
    def verify(self):
        if hashlib.sha256(self.path.read_bytes()).hexdigest() != self.digest: raise ValueError('changed')
    def close(self): self.closed = True

class HeldBuildImage(unittest.TestCase):
    def test_success_and_refusal_gates(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'state-fixture.exe'; path.write_bytes(b'generated')
            record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
            with patch.object(control.bound, 'valid', return_value=True):
                result = control.admit(record, path, Image, 'arm64')
                self.assertEqual(result['imageSha256'], hashlib.sha256(b'generated').hexdigest())
                self.assertEqual(result['processTreeExit'], 'verified')
                for key, value in (('outcome', 'unavailable'), ('cleanup', 'unverified'), ('waitResult', 'nonzero'), ('requestedLinker', 'unavailable')):
                    changed = dict(record); changed[key] = value
                    self.assertEqual(control.admit(changed, path, Image, 'arm64'), control.unavailable())
                self.assertEqual(control.admit(record, 'relative', Image, 'arm64'), control.unavailable())
            with patch.object(control.bound, 'valid', return_value=False):
                self.assertEqual(control.admit(record, path, Image, 'arm64'), control.unavailable())

    def test_verify_or_close_failure_refuses(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'state-fixture.exe'; path.write_bytes(b'generated')
            record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
            for method in ('verify', 'close'):
                with self.subTest(method=method), patch.object(control.bound, 'valid', return_value=True), patch.object(Image, method, side_effect=OSError('private')):
                    self.assertEqual(control.admit(record, path, Image, 'arm64'), control.unavailable())

if __name__ == '__main__': unittest.main()
