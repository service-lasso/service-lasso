import unittest
from windows_reader_stderr_classify import classify, PATTERNS

class Classifier(unittest.TestCase):
    def test_only_fixed_categories(self):
        for category, token in PATTERNS.items():
            self.assertEqual(classify(b'private path ' + token + b' secret'), category)
        self.assertEqual(classify(b'unknown private text'), 'other')
        self.assertEqual(classify(b' '.join(PATTERNS.values())), 'multiple')
        self.assertEqual(classify(b'x' * 262145), 'unavailable')
        self.assertEqual(classify('not bytes'), 'unavailable')
        self.assertEqual(classify(b'\xff' + next(iter(PATTERNS.values()))), 'unavailable')

if __name__ == '__main__': unittest.main()
