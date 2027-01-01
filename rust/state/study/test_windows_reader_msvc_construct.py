import stat
import unittest
from types import SimpleNamespace
import windows_reader_msvc_construct as construct
import windows_reader_msvc_selection as selection

class Construct(unittest.TestCase):
    def test_unique_highest_versions_and_round_trip(self):
        vs=construct.ROOTS[0]; rust=r'C:\Rust\bin'
        def listing(path): return ['14.1.2','14.2.0'] if path.endswith('msvc') else ['10.0.1.0','10.0.2.0']
        def ordinary(_): return SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0)
        values=construct.construct(vs,rust,listing,ordinary)
        result=selection.select(values,vs,rust)
        self.assertTrue(result['compiler'].endswith(r'\14.2.0\bin\hostarm64\arm64\cl.exe'))
        self.assertIn(r'\10.0.2.0\um\arm64',result['requiredLibraries'][1])
    def test_composition_has_no_ambient_overrides(self):
        values={key:'fixed' for key in construct.environment.REQUIRED}
        result=construct.compose({'PATH':'old', 'RUSTUP_HOME':'safe', 'LIB':'host-secret', 'CL':'override', 'TOKEN':'secret'},
                                 ('PATH','RUSTUP_HOME'),values)
        self.assertEqual(result['PATH'],'fixed'); self.assertEqual(result['RUSTUP_HOME'],'safe')
        self.assertEqual(result['LIB'],'fixed'); self.assertNotIn('CL',result); self.assertNotIn('TOKEN',result)
        with self.assertRaises(ValueError): construct.compose({'PATH':'a','Path':'b'},('PATH',),values)

    def test_uncertain_selection_refuses(self):
        good=lambda _: SimpleNamespace(st_mode=stat.S_IFDIR, st_file_attributes=0)
        with self.assertRaises(ValueError): construct.latest('root',lambda _: [],good)
        with self.assertRaises(ValueError): construct.latest('root',lambda _: ['14.1.2'],lambda _: SimpleNamespace(st_mode=stat.S_IFDIR,st_file_attributes=0x400))
        calls=iter([['14.1.2'],['14.2.0']])
        with self.assertRaises(ValueError): construct.latest('root',lambda _:next(calls),good)
        with self.assertRaises(ValueError): construct.construct(r'C:\Foreign',r'C:\Rust\bin',lambda _:['14.1.2'],good)

if __name__ == '__main__': unittest.main()
