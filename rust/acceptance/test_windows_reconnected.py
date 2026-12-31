"""The independent recovery verifier retains every original post-reopen check."""
import hashlib
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

import windows_reconnected as subject


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Reconnected(unittest.TestCase):
    def test_checks_data_replay_catalog_client_and_cli(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            data = home / "data"; data.mkdir()
            (data / "first").write_bytes(b"ok"); (data / "effects").write_bytes(b"x")
            cache = home / "workspace/.service-lasso-operators"; cache.mkdir(parents=True)
            catalog = home / "services"; catalog.mkdir()
            (cache / "client").write_bytes(b"cache"); (catalog / "client").write_bytes(b"catalog")
            launcher, cli, tui = (home / name for name in ("launcher", "cli", "tui"))
            for path in (launcher, cli, tui): path.write_bytes(path.name.encode())
            pin = {"cli": {"binarySha256": sha(cli)}, "tui": {"binarySha256": sha(tui)}}
            baseline = {"cache": subject.current_files(cache), "catalog": subject.current_files(catalog)}
            rows = {"/api/health": {"status": "ok"}, "/api/services": {"services": [{"id": "demo", "lifecycle": {"running": False}}]}}
            fake = types.SimpleNamespace(exercise=lambda *args, **kwargs: {"called": True})
            with patch.dict(sys.modules, {"windows_installed_cli": fake}):
                def verify(): return subject.verify(rows.__getitem__, data, home, launcher, cli, tui, pin, {}, "token", "origin", baseline)
                self.assertEqual(verify(), {"called": True})
                for path, bad, good in ((data / "first", b"bad", b"ok"), (data / "effects", b"xx", b"x"),
                                        (cache / "client", b"bad", b"cache"), (catalog / "client", b"bad", b"catalog"),
                                        (cli, b"bad", b"cli"), (tui, b"bad", b"tui")):
                    path.write_bytes(bad)
                    with self.assertRaises(ValueError): verify()
                    path.write_bytes(good)
                rows["/api/services"]["services"][0]["lifecycle"]["running"] = True
                with self.assertRaises(ValueError): verify()
                rows["/api/services"]["services"][0]["lifecycle"]["running"] = False
                fake.exercise = lambda *args, **kwargs: (cache / "client").write_bytes(b"changed")
                with self.assertRaises(ValueError): verify()


if __name__ == "__main__":
    unittest.main()
