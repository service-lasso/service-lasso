import re
import unittest
from pathlib import Path


class ParityTests(unittest.TestCase):
    def test_child_instrumentation_only(self):
        tests = Path(__file__).resolve().parents[1] / 'tests'
        original = (tests / 'windows_mutex_2804_diagnostic.rs').read_text()
        actual = (tests / 'windows_mutex_2804_child_diagnostic.rs').read_text()
        actual = re.sub(r'^\s*if role == "independent" \{ println!\("\\nMUTEX_CHILD=[a-z-]+"\); \}\n', '\n', actual, flags=re.M)
        actual = re.sub(r'^\s*if std::env::var\("LASSO_2804_ROLE"\).as_deref\(\) == Ok\("independent"\) \{ println!\("\\nMUTEX_CHILD=[a-z-]+"\); \}\n', '\n', actual, flags=re.M)
        actual = re.sub(r'^\s*println!\("\\nMUTEX_CHILD=[a-z-]+"\);\n', '\n', actual, flags=re.M)
        actual = re.sub(r'            if expected == "MUTEX_INDEPENDENT" && let Ok\(value\) = &line \{\n.*?            \}\n(?=            if !sent)', '', actual, flags=re.S)
        self.assertEqual(re.sub(r'\n\s*\n', '\n', actual), re.sub(r'\n\s*\n', '\n', original))


if __name__ == '__main__': unittest.main()
