"""Signing-fixture functional controls, not an update or platform proof."""
import hashlib
import json
import unittest

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from windows_update_signing import signed


class Signing(unittest.TestCase):
    def test_signature_binds_payload_and_native_identity(self):
        key = Ed25519PrivateKey.generate()
        sha, envelope = signed(key, 2, b"fixture", "a" * 40, "windows-aarch64", 123)
        payload = envelope["payload"].encode()
        key.public_key().verify(bytes(envelope["signature"]), payload)
        fields = json.loads(payload)
        self.assertEqual(fields["sourceCommit"], "a" * 40)
        self.assertEqual(fields["host"], "windows-aarch64")
        self.assertEqual(fields["sha256"], hashlib.sha256(b"fixture").hexdigest())
        self.assertEqual(fields["sha256"], sha)
        with self.assertRaises(InvalidSignature):
            key.public_key().verify(bytes(envelope["signature"]), payload + b" ")

    def test_rejects_invalid_fixture_identity(self):
        key = Ed25519PrivateKey.generate()
        for sequence, data, source, host in ((True, b"x", "a" * 40, "windows-x86_64"),
                                             (1, b"", "a" * 40, "windows-x86_64"),
                                             (1, b"x", "bad", "windows-x86_64"),
                                             (1, b"x", "a" * 40, "linux-x86_64")):
            with self.assertRaises(ValueError):
                signed(key, sequence, data, source, host, 123)


if __name__ == "__main__":
    unittest.main()
