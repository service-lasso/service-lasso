import unittest
import windows_reader_cargo_flags as flags

class Flags(unittest.TestCase):
    def test_independent_fixed_observations(self):
        sample = (b'private error[E0432] error: could not compile failed to download '
                  b'linking with `link.exe` access is denied target may not be installed '
                  b'failed to run custom build command secret')
        result = flags.observe(sample)
        self.assertTrue(all(result.values()))
        self.assertTrue(flags.valid(result))
        self.assertNotIn('private', str(result)); self.assertNotIn('secret', str(result))
        self.assertFalse(any(flags.observe(b'unrecognized text').values()))
    def test_each_category_is_distinct_and_nonmatching_errors_stay_false(self):
        samples = {'compile-summary': b'error: could not compile', 'rustc-coded': b'error[E0599]',
                   'build-script': b'failed to run custom build command', 'linker': b'linking with `link.exe`',
                   'toolchain': b'target may not be installed', 'dependency': b'failed to download',
                   'filesystem': b'permission denied'}
        for name, sample in samples.items():
            with self.subTest(name=name):
                result = flags.observe(sample)
                self.assertEqual([key for key, value in result.items() if value], [name])
        self.assertFalse(flags.observe(b'os error 50')['filesystem'])

    def test_invalid_or_inconsistent_refuses(self):
        self.assertEqual(flags.observe(b'\xfferror[E0432]'), flags.unavailable())
        self.assertEqual(flags.observe(b'x' * 262145), flags.unavailable())
        self.assertFalse(flags.valid({'compiler': True}))
        mixed = flags.unavailable(); mixed['filesystem'] = True
        self.assertFalse(flags.valid(mixed))

if __name__ == '__main__': unittest.main()
