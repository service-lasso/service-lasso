"""Controller failure paths need no running service."""
from pathlib import Path
from recovery import evidence_root, check_cli, live_uptime
import shutil
import unittest


class Controller(unittest.TestCase):
    def test_live_stack_requires_fresh_target_observation(self):
        api = "http://127.0.0.1:18080"
        frame = (f"[ RUST · CORE ]\n◆ {api} ▾  Current ● 1 healthy  12:01:05\n"
                 "Services · 1 ──\n› demo  ● healthy │ Native Demo │\n│ Uptime  4s │")
        self.assertEqual(live_uptime(frame, api, 2), 4)
        for old, new in [(api, api + "1"), ("CORE", "SIMULATION"), ("Current", "Stale"),
                         ("1 healthy", "11 healthy"), ("demo ", "other "),
                         ("Native Demo", "Wrong"), ("4s", "2s"), ("4s", "0s"),
                         ("4s", "—"), ("Services · 1", "Services · 10")]:
            with self.subTest(change=old):
                self.assertIsNone(live_uptime(frame.replace(old, new), api, 2))
        self.assertIsNone(live_uptime(frame.replace("12:01:05", "12:01:09"), api, 4))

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
