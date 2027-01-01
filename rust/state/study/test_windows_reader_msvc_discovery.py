import stat
import unittest
from types import SimpleNamespace
import windows_reader_msvc_discovery as discovery

class Discovery(unittest.TestCase):
    def test_only_unique_ordinary_fixed_root(self):
        def one(path):
            if path == discovery.ROOTS[0]: return SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0)
            raise FileNotFoundError()
        self.assertEqual(discovery.discover(one), discovery.ROOTS[0])
        with self.assertRaises(ValueError): discovery.discover(lambda _: SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0))
        with self.assertRaises(ValueError): discovery.discover(lambda _: SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0x400))
        with self.assertRaises(ValueError): discovery.discover(lambda _: (_ for _ in ()).throw(PermissionError()))

if __name__ == '__main__': unittest.main()
