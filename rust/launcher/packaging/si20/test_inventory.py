"""Pure generated inventory controls, pending exact review."""
import io
import tarfile
import unittest
from unittest.mock import patch
import inventory


def archive(rows):
    result = io.BytesIO()
    with tarfile.open(fileobj=result, mode='w:gz') as output:
        for name, data, kind in rows:
            info = tarfile.TarInfo(name)
            info.type = kind
            info.size = len(data)
            output.addfile(info, io.BytesIO(data))
    return result.getvalue()


def image(machine=183):
    result = bytearray(64)
    result[:6] = b'\x7fELF\x02\x01'
    result[18:20] = machine.to_bytes(2, 'little')
    return bytes(result)


class InventoryControls(unittest.TestCase):
    def test_two_native_members_and_closed_hashes(self):
        raw = archive([(name, image(), tarfile.REGTYPE) for name in inventory.TUI])
        members = inventory.inspect(raw, inventory.TUI)
        self.assertEqual(set(members), inventory.TUI)
        self.assertEqual(set(inventory.hashes(raw, members)), {'archive', 'members'})

    def test_aggregate_limit_refuses_multiple_members(self):
        raw = archive([(name, image(), tarfile.REGTYPE) for name in inventory.TUI])
        with patch.object(inventory, 'MAX_TOTAL', 100):
            with self.assertRaises(ValueError): inventory.inspect(raw, inventory.TUI)

    def test_foreign_duplicate_missing_and_link_refuse(self):
        names = sorted(inventory.TUI)
        for rows in ([(names[0], image(), tarfile.REGTYPE)],
                     [(names[0], image(), tarfile.REGTYPE)] * 2,
                     [(names[0], image(62), tarfile.REGTYPE), (names[1], image(), tarfile.REGTYPE)],
                     [(names[0], image(), tarfile.SYMTYPE), (names[1], image(), tarfile.REGTYPE)]):
            with self.assertRaises(ValueError): inventory.inspect(archive(rows), inventory.TUI)


if __name__ == '__main__': unittest.main()
