"""Architecture checks only. Positive journeys require real archives."""
import os
import unittest
from unittest.mock import patch
from installed_linux import native, resolve


def header(machine):
    return b"\x7fELF\x02\x01" + bytes(10) + b"\x03\0" + machine.to_bytes(2, "little") + bytes(44)


class Targets(unittest.TestCase):
    def test_profiles(self):
        for cpu, arch, machine, other in (("x86_64", "x64", 62, 183), ("aarch64", "arm64", 183, 62)):
            host = resolve("Linux", cpu)
            self.assertEqual(host.target, "linux-" + arch)
            self.assertEqual(host.manifest, "linux-" + cpu)
            self.assertEqual(host.triple, cpu + "-unknown-linux-gnu")
            self.assertTrue(host.image(header(machine)))
            self.assertFalse(host.image(header(other)))
            self.assertFalse(host.image(header(machine)[:20]))
            self.assertFalse(host.image(header(machine).replace(b"\x03\0", b"\x01\0")))
            self.assertFalse(host.image(header(machine).replace(b"ELF", b"elf")))

    def test_foreign(self):
        for system, cpu in (("Darwin", "x86_64"), ("Linux", "armv7l"), ("Linux", "i686")):
            with self.assertRaises(ValueError):
                resolve(system, cpu)

    @unittest.skipUnless(os.name == "posix" and os.uname().sysname == "Linux", "Linux")
    def test_no_override(self):
        expected = native()
        with patch.dict(os.environ, TARGET="foreign", HOST="foreign", PROCESSOR_ARCHITECTURE="foreign"):
            self.assertEqual(native(), expected)
