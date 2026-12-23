"""Controller failure paths need no running service."""
from pathlib import Path
from recovery import evidence_root, check_cli
import shutil
import unittest


class Controller(unittest.TestCase):
    def test_teardown_failure_keeps_evidence(self):
        with self.assertRaises(TimeoutError):
            with evidence_root() as root:
                marker = Path(root) / "workspace"
                marker.mkdir()
                raise TimeoutError("teardown")
        self.assertTrue(marker.is_dir())
        shutil.rmtree(root)

    def test_error_envelope_and_stale_target_fail(self):
        for response in [{"error": "bad"}, {"rows": [
                {"serviceId": "other", "running": "yes", "displayName": "Native Demo"}]}]:
            with self.assertRaises(AssertionError):
                check_cli(["service", "list"], response)


if __name__ == "__main__":
    unittest.main()
