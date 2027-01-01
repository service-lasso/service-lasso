import unittest
import windows_reader_lld_flags as flags


class LldFlags(unittest.TestCase):
    def test_fixed_complete_lines_only(self):
        cases = {
            'unknown-codegen-option': b'error: unknown codegen option: example\n',
            'invalid-linker-flavor': b'error: unknown linker flavor: example\n',
            'target-specification': b'error: error loading target specification: example\n',
            'missing-target-crate': b"error[E0463]: can't find crate for example\n",
            'linker-not-found': b'error: linker `lld-link` not found\n',
            'linker-execution': b'error: could not exec the linker\n',
        }
        for name, sample in cases.items():
            with self.subTest(name=name):
                result = flags.observe(sample)
                self.assertTrue(flags.valid(result))
                self.assertEqual({key for key, value in result.items() if value}, {name})
                self.assertFalse(any(flags.observe(b'prefix ' + sample).values()))
        self.assertTrue(all(value is False for value in flags.observe(b'error: could not compile example\n').values()))

    def test_incomplete_malformed_and_large_are_unavailable(self):
        for sample in (b'error: unknown codegen option: x', b'error: linker `x` not found\n\xff', b'x' * 262145, None):
            self.assertEqual(flags.observe(sample), flags.unavailable())
        self.assertFalse(flags.valid(dict(flags.unavailable(), extra=None)))
        self.assertFalse(flags.valid(dict(flags.unavailable(), **{'linker-execution': True})))


if __name__ == '__main__':
    unittest.main()
