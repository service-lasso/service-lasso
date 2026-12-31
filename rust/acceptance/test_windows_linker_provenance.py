"""Fixed tool-version parsing controls; no native qualification."""
import unittest
from windows_linker_provenance import compiler_version, linker_version


class Provenance(unittest.TestCase):
    def test_exact_native_host_and_unambiguous_versions(self):
        triple = "aarch64-pc-windows-msvc"
        raw = ("release: 1.100.0\r\ncommit-hash: " + "a"*40 + "\r\nhost: " + triple + "\r\n").encode()
        self.assertEqual(compiler_version(raw, triple)["release"], "1.100.0")
        self.assertEqual(linker_version(b"LLD 20.1.8 (compatible)\r\n", b""), "20.1.8")
        for invalid in (raw + b"host: duplicate\n", raw.replace(triple.encode(), b"x86_64-pc-windows-msvc"),
                        raw.replace(b"a"*40, b"private")):
            with self.assertRaises(ValueError): compiler_version(invalid, triple)
        with self.assertRaises(ValueError): linker_version(b"LLD 20.1.8\nLLD 21.0.0\n", b"")


if __name__ == "__main__": unittest.main()
