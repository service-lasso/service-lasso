"""The Windows runner reaches the real shared installer with its output root."""
import hashlib
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import windows_cold_install

ROOT = Path(__file__).resolve().parents[2]
RECIPE = runpy.run_path(str(ROOT / 'scripts/installed-hosts.py'))


class Captured(Exception): pass


class ColdInstall(unittest.TestCase):
    def test_both_roles_reach_real_cargo_invocation_with_isolated_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve(); sources = root / 'sources'; core = sources / 'core'
            output = root / 'output'; output.mkdir()
            archive = root / 'generated.zip'; archive.write_bytes(b'generated fixture')
            pin = dict(path=str(archive), sha256=hashlib.sha256(archive.read_bytes()).hexdigest(),
                       version='0.1.0-dev.abcdef0')
            for role in ('cli', 'tui'):
                with self.subTest(role=role):
                    service = core / 'services' / ('@' + role); service.mkdir(parents=True)
                    (service / 'service.json').write_bytes((ROOT / 'services' / ('@' + role) / 'service.json').read_bytes())
                    home = root / ('home-' + role)
                    with patch.object(subprocess, 'run', side_effect=Captured) as invoke:
                        with self.assertRaises(Captured):
                            windows_cold_install.run(RECIPE, sources, home, 'win32-x64', role, pin, output)
                    args = invoke.call_args.args[0]
                    self.assertEqual(args[args.index('--target-dir') + 1], output / 'catalog-build')
                    self.assertEqual(args[args.index('--manifest-path') + 1], 'rust/catalog/Cargo.toml')
                    self.assertEqual(invoke.call_args.kwargs['cwd'], core)
                    self.assertEqual(invoke.call_args.kwargs['env']['LASSO_COLD_OPERATOR'], '@' + role)
                    self.assertEqual(invoke.call_args.kwargs['timeout'], 900)
                    self.assertTrue(invoke.call_args.kwargs['check'])

    def test_both_roles_validate_installed_payload_and_archive(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve(); sources = root / 'sources'; core = sources / 'core'
            output = root / 'output'; output.mkdir()
            archive = root / 'generated.zip'; raw = b'generated fixture'; archive.write_bytes(raw)
            payload = b'generated executable'
            pin = dict(path=str(archive), sha256=hashlib.sha256(raw).hexdigest(),
                       binarySha256=hashlib.sha256(payload).hexdigest(), version='0.1.0-dev.abcdef0')
            for role in ('cli', 'tui'):
                with self.subTest(role=role):
                    service = core / 'services' / ('@' + role); service.mkdir(parents=True)
                    (service / 'service.json').write_bytes((ROOT / 'services' / ('@' + role) / 'service.json').read_bytes())
                    home = root / ('home-' + role)
                    def cargo(*_args, **_kwargs):
                        entry = home / 'workspace/.service-lasso-operators/generated'; (entry / 'payload').mkdir(parents=True)
                        name = ('service-lassoctl' if role == 'cli' else 'service-lasso-tui') + ('.exe' if os.name == 'nt' else '')
                        command = entry / 'payload' / name; command.write_bytes(payload)
                        (entry / 'source.archive').write_bytes(raw)
                        (home / 'services' / ('@' + role) / 'installed-path').write_text(str(command))
                        return subprocess.CompletedProcess([], 0, 'test cold::install_operator ... ok\n')
                    with patch.object(subprocess, 'run', side_effect=cargo):
                        command, source = windows_cold_install.run(RECIPE, sources, home, 'win32-x64', role, pin, output)
                    self.assertEqual(command.read_bytes(), payload)
                    self.assertEqual(source.read_bytes(), raw)


if __name__ == '__main__': unittest.main()
