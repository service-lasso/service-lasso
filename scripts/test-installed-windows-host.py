"""Source-level PE parser controls; does not simulate native Windows evidence."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("host", Path(__file__).with_name("installed-windows-host.py"))
host = importlib.util.module_from_spec(spec)
spec.loader.exec_module(host)


def image(machine):
    data = bytearray(256)
    data[:2] = b"MZ"
    data[60:64] = (64).to_bytes(4, "little")
    data[64:68] = b"PE\0\0"
    data[68:70] = machine.to_bytes(2, "little")
    data[84:86] = (112).to_bytes(2, "little")
    data[86:88] = (2).to_bytes(2, "little")
    data[88:90] = b"\x0b\x02"
    return data


class PEControls(unittest.TestCase):
    def test_native_machine_is_read_from_image(self):
        for machine in (0x8664, 0xAA64):
            self.assertEqual(host.pe_machine(image(machine)), machine)

    def test_rejects_truncated_or_non_executable_images(self):
        for offset, replacement in ((0, b"NO"), (64, b"NOPE"), (84, b"\x00\x00"),
                                    (86, b"\x00\x00"), (86, b"\x02\x20"), (88, b"\x0b\x01")):
            candidate = image(0x8664)
            candidate[offset:offset + len(replacement)] = replacement
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                host.pe_machine(candidate)
        with self.assertRaises(ValueError):
            host.pe_machine(image(0x8664)[:70])


if __name__ == "__main__":
    unittest.main()
