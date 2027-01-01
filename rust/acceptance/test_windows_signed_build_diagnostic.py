"""Closed signed build failure is bound to an admissible parent diagnostic."""
from copy import deepcopy
from pathlib import Path
import json
import os
import runpy
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

import windows_owned_build
import windows_package_diagnostics
import windows_signed_build_diagnostic as detail
import windows_signed_diagnostic
import windows_signed_release
from windows_signed_cargo_identity import BindingError

SOURCE = 'a' * 40


def sample():
    parent = dict(primary=dict(stage='build-binding', reason='signed test-build refused'),
                  cleanup=['prior-build-jobs-empty', 'verified-job-empty'],
                  observation=windows_signed_diagnostic.project(b'', b'', None),
                  layout=dict(inheritedTarget='different', inheritedBuild='unset', targetEnv='matches', buildEnv='matches',
                              reportedParent='other', physicalParent='unavailable', physicalShape=[],
                              testName='other', cargoParent='unavailable'),
                  fixtureDisposition='ephemeral-not-exported')
    error = windows_owned_build.BuildFailure('verified-job-empty', 'exit-status', 'nonzero', 'zero', 'unavailable', 'cargo-compile')
    return parent, windows_package_diagnostics.project('build-core', error)


class SignedBuildDiagnostic(unittest.TestCase):
    def test_signed_caller_retains_original_failure_when_detail_write_fails(self):
        parent, owned = sample()
        error = BindingError(parent['primary']['reason'], parent['layout'], parent['cleanup'])
        error.owned_build = owned; error.owned_stage = 'test-build'
        job = types.ModuleType('windows_owned_job'); job.OwnedJob = object
        handles = types.ModuleType('windows_process_handles'); handles.Held = object
        images = types.ModuleType('windows_job_images')
        modules = {'windows_owned_job': job, 'windows_process_handles': handles, 'windows_job_images': images}
        env = dict(TEST_SOURCE_SHA=SOURCE, GITHUB_RUN_ID='123', GITHUB_RUN_ATTEMPT='1')
        with patch.dict(sys.modules, modules), patch.dict(os.environ, env):
            runner = runpy.run_path(str(Path(__file__).with_name('windows_signed_update.py')))['run']
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                with patch.object(windows_signed_release, 'prepare', side_effect=error):
                    with self.assertRaisesRegex(ValueError, '^signed test-build refused$'):
                        runner(root, root, root, {'core':{}}, 'win32-arm64', None, [])
                actual_parent = json.loads((root / 'signed-diagnostic.json').read_text())
                self.assertEqual(actual_parent, parent)
                self.assertEqual(json.loads((root / 'signed-build-substage.json').read_text())['stage'], 'test-build')
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp); failure = OSError('private')
                with patch.object(windows_signed_release, 'prepare', side_effect=error), patch.object(detail, 'write', side_effect=failure):
                    with self.assertRaisesRegex(ValueError, '^signed test-build refused$') as caught:
                        runner(root, root, root, {'core':{}}, 'win32-arm64', None, [])
                self.assertIs(caught.exception.__cause__, failure)
                self.assertEqual(json.loads((root / 'signed-diagnostic.json').read_text()), parent)

    def test_exact_parent_failure_and_private_refusals(self):
        parent, owned = sample()
        value = detail.make(parent, owned, 'test-build', 'win32-arm64', SOURCE, '123', '1')
        self.assertEqual(value['owned']['stderrClass'], 'cargo-compile')
        self.assertEqual(value['stage'], 'test-build')
        for field, replacement in (('phase', 'private'), ('ownedStage', 'private'), ('stderrClass', 'private'),
                                   ('disposition', 'unknown')):
            bad = dict(owned, **{field: replacement})
            with self.assertRaises(ValueError): detail.make(parent, bad, 'test-build', 'win32-arm64', SOURCE, '123', '1')
        for change in (lambda p: p['cleanup'].append('unverified'), lambda p: p['primary'].update(reason='private'),
                       lambda p: p.update(private='private')):
            bad = deepcopy(parent); change(bad)
            with self.assertRaises(ValueError): detail.make(bad, owned, 'test-build', 'win32-arm64', SOURCE, '123', '1')
        with self.assertRaises(ValueError): detail.make(parent, owned, 'fixture-build', 'win32-arm64', SOURCE, '123', '1')
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / 'detail.json'; detail.write(path, parent, owned, 'test-build', 'win32-arm64', SOURCE, '123', '1')
            self.assertEqual(json.loads(path.read_bytes()), value)
            with self.assertRaises(FileExistsError): detail.write(path, parent, owned, 'test-build', 'win32-arm64', SOURCE, '123', '1')
            self.assertNotIn('private', path.read_text())


if __name__ == '__main__': unittest.main()
