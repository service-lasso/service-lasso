import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import prior_reader as study

class Study(unittest.TestCase):
    def make(self, root):
        state = root / ".service-lasso/native-state"
        state.mkdir(parents=True)
        value = {"schemaVersion":"service-lasso.native-state.v1", "generation":0, "documents":{}}
        for name in ("state.json", "accepted.json"):
            (state / name).write_text(json.dumps(value))
        return state

    def test_shapes_are_bounded_and_distinct(self):
        for phase in study.PHASES:
            with self.subTest(phase=phase), tempfile.TemporaryDirectory() as temp:
                root = Path(temp); state = self.make(root)
                study.shape(root, phase)
                current = json.loads((state / "state.json").read_text())
                self.assertEqual(current.get("minimumReaderVersion"), 3 if phase in ("published", "accepted", "committed") else None)
                self.assertEqual((state / "candidate.json").exists(), phase in ("candidate", "journal"))
                self.assertEqual((state / "journal.json").exists(), phase in ("journal", "published", "accepted"))
                self.assertEqual(json.loads((state / "accepted.json").read_text()).get("minimumReaderVersion"), 3 if phase in ("accepted", "committed") else None)

    def test_snapshot_detects_bytes_identity_and_unexpected_members(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); state = self.make(root)
            before = study.snapshot(root)
            (state / "state.json").write_text("changed")
            self.assertNotEqual(before, study.snapshot(root))
            if os.name != "nt":
                os.symlink(state / "state.json", state / "link")
                with self.assertRaises(ValueError): study.snapshot(root)

    def test_failed_study_retains_owned_fixture(self):
        with tempfile.TemporaryDirectory() as temp:
            class Failed: returncode = 1
            with patch.object(study, "invoke", return_value=Failed()):
                with self.assertRaises(RuntimeError): study.run(Path("reader"), Path(temp))
            self.assertEqual(len(list(Path(temp).iterdir())), 1)

if __name__ == "__main__":
    unittest.main()
