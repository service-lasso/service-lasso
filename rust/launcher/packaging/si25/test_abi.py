"""Pure version-need controls, pending exact review."""
import unittest
import abi

class AbiControls(unittest.TestCase):
    def test_strong_and_weak_are_distinguished(self):
        text='Version needs section\nName: GLIBC_2.35 Flags: none Version: 2\nName: GLIBC_2.39 Flags: WEAK Version: 3\n'
        self.assertEqual(abi.parse(text),{'strongMax':'2.35','weak':['2.39']})
        with self.assertRaises(ValueError): abi.parse(text.replace('GLIBC_2.39 Flags: WEAK','GLIBC_2.39 Flags: none'))
    def test_unknown_or_unparsed_dynamic_needs_refuse(self):
        for text in ('Version needs section\nunknown', 'Shared library: [libc.so.6]', 'Version needs section\nName: GLIBC_2.35 Flags: mystery Version: 2', 'Version needs section\nName: GLIBC_2.34 Flags: none Version: 2\nName: GLIBC_2.39 Flags: ???'):
            with self.assertRaises(ValueError): abi.parse(text)
        self.assertEqual(abi.parse('There is no dynamic section in this file.'),{'strongMax':None,'weak':[]})

if __name__=='__main__': unittest.main()
