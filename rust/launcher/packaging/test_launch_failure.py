import io
import unittest
from launch_failure import phase, classify

LINE = b"[service-lasso] native launch unconfirmed at command-custody\n"


class FailureTests(unittest.TestCase):
    def test_closed_categories(self):
        self.assertEqual(phase(io.BytesIO(b"private\n" + LINE)), "command-custody")
        self.assertEqual(classify(LINE.replace(b"\n", b"\r\n")), "command-custody")
        for data in (LINE * 2, LINE[:-1], b"secret" + LINE, LINE + LINE[:-1],
                     LINE.replace(b"command-custody", b"private"), b"\xff\n",
                     LINE + b"x" * 4096, LINE.replace(b"\n", b"\r\r\n")):
            self.assertEqual(classify(data), "unknown")

    def test_read_limit(self):
        source = io.BytesIO(b"x" * 8192)
        self.assertEqual(phase(source), "unknown")
        self.assertEqual(source.tell(), 4097)
