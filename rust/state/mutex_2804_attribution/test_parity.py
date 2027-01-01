import re
import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_instrumentation_only_adds_stage_prints(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804.rs').read_text()
        instrumented = (tests / 'windows_mutex_2804_diagnostic.rs').read_text()
        self.assertEqual(re.sub(r'^        println!\("\\nMUTEX_STAGE=[a-z-]+"\);\n', '', instrumented, flags=re.M), original)


if __name__ == '__main__': unittest.main()
