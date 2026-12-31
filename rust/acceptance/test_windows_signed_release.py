"""Portable staging controls; hosted native proof remains separate."""
from contextlib import ExitStack
from pathlib import Path
import tempfile
import types
import unittest

from windows_signed_release import stage, ADMITTED_RELEASE_PROFILE


class ReleaseStage(unittest.TestCase):
    def test_release_profile_remains_unadmitted(self):
        self.assertIs(ADMITTED_RELEASE_PROFILE, False)

    def test_stages_fresh_exact_bytes_and_refuses_reuse(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); source = root / "source"; source.mkdir()
            files = {name: source / (name + ".exe") for name in ("test", "fixture", "recovery")}
            for name, path in files.items():
                path.write_bytes(("native-" + name).encode())
            prepared = {**files, "handles": []}
            with ExitStack() as stack:
                staged = stage(root, prepared, stack, "win32-x64", types.SimpleNamespace(native=lambda raw, host: None))
                for name in files:
                    self.assertEqual(staged[name].read_bytes(), files[name].read_bytes())
                with self.assertRaisesRegex(ValueError, "signed fixture directory exists"):
                    stage(root, prepared, stack, "win32-x64", types.SimpleNamespace(native=lambda raw, host: None))


if __name__ == "__main__":
    unittest.main()
