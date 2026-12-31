"""Raw binary frame and CRLF-negative controls."""
import io
from pathlib import Path
import subprocess
import sys
import unittest
import windows_retained_protocol as protocol


class Frames(unittest.TestCase):
    def test_binary_frames_and_invalid_lines(self):
        stream = io.BytesIO()
        protocol.write_marker(stream, "READY"); protocol.write_marker(stream, "LOSS")
        protocol.write_result(stream, {"ok": True})
        self.assertEqual(stream.getvalue(), b'READY\nLOSS\n{"ok":true}\n')
        self.assertEqual(protocol.validate(b"READY\n"), b"READY\n")
        with self.assertRaisesRegex(ValueError, "framing-crlf"):
            protocol.validate(b"READY\r\n")
        for raw in (b"", b"READY", b"READY\nEXTRA\n", b"x" * 4096 + b"\n"):
            with self.assertRaisesRegex(ValueError, "framing-malformed"):
                protocol.validate(raw)
        with self.assertRaises(ValueError): protocol.write_marker(stream, "OTHER")

    def test_real_child_stdout_is_binary_lf(self):
        source = ("import sys; sys.path.insert(0, sys.argv[1]); import windows_retained_protocol as p; "
                  "p.write_marker(sys.stdout.buffer, 'READY'); p.write_marker(sys.stdout.buffer, 'LOSS'); "
                  "p.write_result(sys.stdout.buffer, {'ok': True})")
        child = subprocess.run([sys.executable, "-I", "-B", "-c", source, str(Path(__file__).resolve().parent)],
                               capture_output=True, check=True, timeout=10)
        self.assertEqual(child.stdout, b'READY\nLOSS\n{"ok":true}\n')
        self.assertEqual(child.stderr, b"")


if __name__ == "__main__": unittest.main()
