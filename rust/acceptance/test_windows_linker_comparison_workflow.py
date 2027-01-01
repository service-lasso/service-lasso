"""Only fixed closed receipts leave the generated linker comparison."""
from pathlib import Path
import re
import unittest

WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/windows-linker-comparison-2740.yml"
EXPECTED = {"${{ runner.temp }}/linker-baseline.json", "${{ runner.temp }}/linker-alternative.json",
            "${{ runner.temp }}/linker-comparison.json", "${{ runner.temp }}/linker-diagnostic.json",
            "${{ runner.temp }}/linker-size.json", "${{ runner.temp }}/linker-observation.json", "${{ runner.temp }}/linker-image-detail.json"}


def validate(text):
    marker = "uses: actions/upload-artifact@"
    if text.count(marker) != 1: raise ValueError("comparison upload count")
    block = text.split(marker, 1)[1]
    match = re.search(r"(?m)^          path: \|\n((?:            [^\n]+\n)+)", block)
    if not match: raise ValueError("comparison upload shape")
    paths = [line.strip() for line in match.group(1).splitlines()]
    if len(paths) != len(EXPECTED) or set(paths) != EXPECTED: raise ValueError("comparison upload paths")


class Workflow(unittest.TestCase):
    def test_only_closed_receipts_are_uploaded(self):
        text = WORKFLOW.read_text(encoding="utf-8"); validate(text)
        for changed in (text.replace("/linker-comparison.json", "/private.json"),
                        text.replace("${{ runner.temp }}/linker-baseline.json",
                                     "${{ runner.temp }}/linker-baseline.json\n            ${{ runner.temp }}/private.json")):
            with self.assertRaises(ValueError): validate(changed)


if __name__ == "__main__": unittest.main()
