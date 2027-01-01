"""SPEC-2787. Capture builder and probe commands without a native toolchain."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

CORE = Path(__file__).resolve().parents[1]
HOSTS = runpy.run_path(str(CORE / "scripts/installed-hosts.py"))


class Captured(Exception):
    pass


@patch.dict(os.environ, {"CARGO_TARGET_DIR": "shared", "CARGO_BUILD_BUILD_DIR": "shared"})
class BuildIsolation(unittest.TestCase):
    def assert_target(self, invoke, target):
        argv = invoke.call_args.args[0]
        self.assertEqual(argv[argv.index("--target-dir") + 1], target)
        for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"):
            self.assertEqual(invoke.call_args.kwargs["env"][key], str(target))

    def test_revision_targets(self):
        output = CORE / "unused-output"
        for role in ("core", "cli", "before-core", "before-cli"):
            with self.subTest(role=role), patch.object(subprocess, "run", side_effect=Captured) as invoke:
                with self.assertRaises(Captured):
                    HOSTS["build"](CORE, output, role, "linux-x64")
                self.assert_target(invoke, output / (role + "-build"))

    def test_catalog_target(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            archive = root / "test.tar.gz"
            archive.write_bytes(b"probe")
            candidate = dict(HOSTS["pin"](archive), version="0.1.0")
            for client in ("cli", "tui"):
                with self.subTest(client=client), patch.object(subprocess, "run", side_effect=Captured) as invoke:
                    with self.assertRaises(Captured):
                        HOSTS["install"](CORE, root, "linux-x64", client, candidate, root / "output")
                    self.assert_target(invoke, root / "output/catalog-build")


if __name__ == "__main__":
    unittest.main()
