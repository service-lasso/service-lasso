import unittest
from windows_terminal_diagnostics import framing

class Framing(unittest.TestCase):
    def test_closed_classification(self):
        self.assertEqual(framing(b'\x1b[2Jhello\x1b]0;PRIVATE\x07')["firstNonCsi"], "osc")
        self.assertEqual(framing(b'\x1b[1;2Hhello')["firstNonCsi"], "none")
        self.assertEqual(framing(b'\x1b(Bprivate')["firstNonCsi"], "charset")
        self.assertEqual(framing(b'\x1b[123')["firstNonCsi"], "incomplete-csi")
        self.assertNotIn("PRIVATE", str(framing(b'\x1b]PRIVATE\x07')))

if __name__ == '__main__':
    unittest.main()
