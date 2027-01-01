import unittest
import windows_reader_linker_flags as flags

class Flags(unittest.TestCase):
    def test_known_codes_and_general_patterns(self):
        sample = (b'error: linking with `C:/private/link.exe` failed: exit code: 1\n'
                  b'LINK : fatal error LNK1181: cannot open input file private.lib\n'
                  b'error: could not compile generated')
        value = flags.observe(sample)
        for key in ('linker-invocation-failed', 'missing-library-or-input', 'lnk1181', 'generic-compile-summary'):
            self.assertTrue(value[key])
        self.assertFalse(value['architecture-mismatch']); self.assertFalse(value['lnk1104'])
        self.assertNotIn('private', str(value))
        for code in ('lnk1104', 'lnk1181', 'lnk1112', 'lnk2019', 'lnk2001', 'lnk1120'):
            self.assertTrue(flags.observe(code.upper().encode())[code])
            self.assertFalse(flags.observe((code + '9').encode())[code])
    def test_missing_tool_and_uncertain_input(self):
        self.assertTrue(flags.observe(b'error: linker `link.exe` not found')['linker-tool-missing'])
        self.assertTrue(flags.observe(b"'link.exe' is not recognized")['linker-tool-missing'])
        self.assertFalse(flags.observe(b'lnk11049')['missing-library-or-input'])
        self.assertEqual(flags.observe(b'\xfflinker `link.exe` not found'), flags.unavailable())
        self.assertEqual(flags.observe(b'x' * 262145), flags.unavailable())
        value=flags.unavailable(); value['lnk1104']=True
        self.assertFalse(flags.valid(value))
        self.assertFalse(any(flags.observe(b'other text').values()))

if __name__ == '__main__': unittest.main()
