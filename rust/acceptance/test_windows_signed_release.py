"""Portable staging controls; hosted native proof remains separate."""
from contextlib import ExitStack
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch
import hashlib

import windows_signed_release
import windows_owned_build
from windows_signed_cargo_identity import BindingError
from windows_signed_release import stage, ADMITTED_RELEASE_PROFILE


class ReleaseStage(unittest.TestCase):
    def test_signed_build_reuses_selection_and_retains_owned_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary); sources = root / 'sources'; core = sources / 'core'
            bins = core / 'rust/api/src/bin'; bins.mkdir(parents=True)
            for name in ('lasso-api', 'lasso-gateway'): (bins / (name + '.rs')).write_text('generated')
            output = root / 'output'; target = output / 'core-build-current/aarch64-pc-windows-msvc/release'
            target.mkdir(parents=True)
            names = ('lasso-api.exe', 'lasso-gateway.exe', 'lasso-process-custodian.exe')
            files = {name: (('image-' + name).encode(), 0) for name in names}
            for name in names: (target / name).write_bytes(files[name][0])
            archive = output / 'core.tar.gz'; archive.write_bytes(b'archive')
            hashes = {name: hashlib.sha256(files[name][0]).hexdigest() for name in names}
            pin = dict(path=str(archive), sha256=hashlib.sha256(b'archive').hexdigest(), revision='a' * 40, version='0.1.0-dev.aaaaaaaa')
            class Held:
                def __init__(self): self.count = 0
                def verify(self): self.count += 1
            held = Held(); calls = []
            error = windows_owned_build.BuildFailure('verified-job-empty', 'exit-status', 'nonzero', 'zero', 'unavailable', 'cargo-compile')
            def run(argv, **kwargs):
                calls.append((argv, kwargs['env']))
                if argv[1] == 'test': raise error
                return b'generated'
            def selection(env, host, handles):
                self.assertEqual(host, 'win32-arm64'); self.assertEqual(handles, [held])
                return dict(env, RUSTC='held-compiler', CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER='held-linker')
            targets = {name: bins / (name + '.rs') for name in ('lasso-api', 'lasso-gateway')}
            inputs = types.SimpleNamespace(core=lambda *_: hashes, files=lambda _: files)
            with patch.object(windows_signed_release.windows_core_linker, 'apply_existing', side_effect=selection), \
                 patch.object(windows_signed_release.windows_owned_build, 'run', side_effect=run), \
                 patch.object(windows_signed_release.windows_cargo_messages, 'package', return_value=('package', targets)), \
                 patch.object(windows_signed_release.shutil, 'which', return_value=str(root / 'cargo')):
                with self.assertRaises(BindingError) as caught:
                    windows_signed_release.prepare(output, sources, pin, 'win32-arm64', inputs, [held])
            self.assertEqual(caught.exception.owned_stage, 'test-build')
            self.assertEqual(caught.exception.owned_build['rootExitBeforeCleanup'], 'nonzero')
            self.assertEqual(caught.exception.owned_build['stderrClass'], 'cargo-compile')
            self.assertEqual(caught.exception.cleanup, ['prior-build-jobs-empty', 'verified-job-empty'])
            self.assertGreaterEqual(held.count, 2)
            self.assertEqual([call[0][1] for call in calls], ['metadata', 'build', 'test'])
            self.assertTrue(all(call[1]['RUSTC'] == 'held-compiler' for call in calls))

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
