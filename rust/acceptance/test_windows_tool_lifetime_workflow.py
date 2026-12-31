"""The temporary native experiment uploads only its closed receipt."""
from pathlib import Path
import unittest

WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/windows-tool-lifetime-2740.yml"


def validate(text):
    marker = "uses: actions/upload-artifact@"
    if text.count(marker) != 1:
        raise ValueError("lifetime upload count")
    block = text.split(marker, 1)[1]
    paths = [line.strip() for line in block.splitlines() if line.strip().startswith("path:")]
    if paths != ["path: ${{ runner.temp }}/tool-lifetime.json"]:
        raise ValueError("lifetime upload path")


class Workflow(unittest.TestCase):
    def test_only_closed_receipt_is_uploaded(self):
        text = WORKFLOW.read_text(encoding="utf-8"); validate(text)
        for changed in (text.replace("/tool-lifetime.json", "/private.json"),
                        text.replace("path: ${{ runner.temp }}/tool-lifetime.json", "path: ${{ runner.temp }}")):
            with self.assertRaises(ValueError): validate(changed)


if __name__ == "__main__":
    unittest.main()
