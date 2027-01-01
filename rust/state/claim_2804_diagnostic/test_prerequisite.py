"""Pure line-ending and rust-host classification controls."""
import hashlib
import unittest
import prerequisite


class PrerequisiteControls(unittest.TestCase):
    def test_line_endings_require_exact_normalized_bytes(self):
        source=b'a\nb\n';pin=hashlib.sha256(source).hexdigest()
        self.assertEqual(prerequisite.line_endings(source,pin),'exact')
        self.assertEqual(prerequisite.line_endings(source.replace(b'\n',b'\r\n'),pin),'crlf')
        for value in (b'a\r\nb\n',b'a\rb\n',b'foreign'):
            self.assertEqual(prerequisite.line_endings(value,pin),'other')
        self.assertEqual(prerequisite.line_endings(None,pin),'unavailable')

    def test_rust_host_accepts_lf_or_crlf_and_refuses_ambiguity(self):
        for raw in (b'host: aarch64-pc-windows-msvc\n',b'host: aarch64-pc-windows-msvc\r\n'):
            self.assertEqual(prerequisite.rust_host(raw),'expected')
        self.assertEqual(prerequisite.rust_host(b'host: x86_64-pc-windows-msvc\n'),'other')
        self.assertEqual(prerequisite.rust_host(b'host: aarch64-pc-windows-msvc\nhost: x\n'),'unavailable')
        self.assertEqual(prerequisite.rust_host(None),'unavailable')


if __name__=='__main__':unittest.main()
