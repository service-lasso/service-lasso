import json
from pathlib import Path
import tempfile
import unittest
import windows_interrupted_substage as substage


class Substage(unittest.TestCase):
    def test_closed_categories_and_values(self):
        for stage in ("gateway-acquisition", "ready-event", "baseline-child", "journal", "replay", "data"):
            self.assertEqual(substage.project(stage), {"qualified": False,
                "scope": "interrupted-update-reopen-substage", "substage": stage})
        for value in (None, True, 3, "other", "C:/private"):
            with self.assertRaises(ValueError): substage.project(value)

    def test_closed_exclusive_receipt(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "receipt.json"
            substage.write(path, "journal")
            self.assertEqual(json.loads(path.read_text()), substage.project("journal"))
            self.assertNotIn(root, path.read_text())
            with self.assertRaises(FileExistsError): substage.write(path, "journal")
            with self.assertRaises(ValueError): substage.write(Path(root) / "invalid", "private")


if __name__ == "__main__": unittest.main()
