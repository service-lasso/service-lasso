import io
from pathlib import Path
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_linker_observation as control
import windows_reader_linker_flags as flags

class StderrAttribution(unittest.TestCase):
    def test_workflow_preserves_reviewed_source_and_custody_gates(self):
        root = Path(__file__).resolve().parents[3]
        text = (root / '.github/workflows/retained-windows-linker-observation.yml').read_text()
        self.assertIn('422a0623f5d19770cecbb1a109f4c0eb5d287edb', text)
        self.assertIn('aarch64-pc-windows-msvc', text)
        self.assertIn('--cargo-home $attributionCargoHome', text)
        self.assertLess(text.index('windows_reader_job_control.py |'), text.index('windows_reader_image_control.py |'))
        self.assertLess(text.index('windows_reader_image_control.py |'), text.index('windows_reader_linker_observation.py --source'))
        self.assertNotIn('windows_reader_fixture_control.py', text)
        self.assertLess(text.index('windows_reader_image_control.py |'), text.index('windows_reader_linker_prereq.py |'))
        self.assertLess(text.index('windows_reader_linker_prereq.py |'), text.index('windows_reader_linker_observation.py --source'))

    def test_helper_parity(self):
        root = Path(__file__).resolve().parent
        prior = (root / 'windows_reader_fixture_build_wait.py').read_text()
        candidate = (root / 'windows_reader_fixture_build_stderr.py').read_text()
        self.assertEqual(candidate.count('job=captured_job('), 1)
        self.assertEqual(candidate.count('stderr=subprocess.PIPE'), 1)
        self.assertEqual(candidate.replace('job=captured_job(', 'job=OwnedJob(')
                         .replace('stderr=subprocess.PIPE', 'stderr=subprocess.DEVNULL'), prior)

    def test_nonzero_only_emits_fixed_observed_text(self):
        helper = SimpleNamespace()
        job = SimpleNamespace(process=SimpleNamespace(stderr=io.BytesIO(b'private error: linker `link.exe` not found secret'),
                        wait=lambda **_: 1), bound=object())
        helper.OwnedJob = lambda **_: job
        helper.settle = lambda *_: None
        def build():
            for stage in ('config', 'image'):
                helper.mark(stage + '-enter'); helper.mark(stage + '-done')
            try:
                helper.mark('spawn-enter')
                helper.captured_job()
                helper.mark('spawn-done'); helper.mark('wait-enter')
                if helper.wait_observed(job.process, 1) != 0: raise ValueError('private')
            finally:
                for stage in ('settlement', 'image-close'):
                    helper.mark(stage + '-enter'); helper.mark(stage + '-done')
        helper.build = build
        result = control.child_build(helper, ())
        self.assertEqual(result['waitResult'], 'nonzero')
        self.assertTrue(result['stderrFlags']['linker-tool-missing'])
        self.assertFalse(result['stderrFlags']['architecture-mismatch'])
        self.assertEqual(result['cleanup'], 'observed')
        self.assertNotIn('secret', str(result))
        self.assertTrue(control.valid(result))

    def test_start_failure_settles_owned_job(self):
        calls=[]
        helper=SimpleNamespace()
        job=SimpleNamespace(process=SimpleNamespace(stderr=io.BytesIO(b'')), bound=object())
        helper.OwnedJob=lambda **_: job
        helper.settle=lambda *_: calls.append('settle')
        def build():
            try:
                helper.mark('config-enter'); helper.mark('config-done')
                helper.mark('image-enter'); helper.mark('image-done'); helper.mark('spawn-enter')
                helper.captured_job()
            finally:
                helper.mark('settlement-enter'); helper.mark('settlement-done')
                helper.mark('image-close-enter'); helper.mark('image-close-done')
        helper.build=build
        with patch.object(control.Capture, 'start', side_effect=RuntimeError('private')):
            result=control.child_build(helper, ())
        self.assertEqual(calls, ['settle'])
        self.assertEqual(result['cleanup'], 'unverified')
        self.assertEqual(result['stderrFlags'], flags.unavailable())

    def test_capture_failure_never_reports_success(self):
        helper = SimpleNamespace()
        job = SimpleNamespace(process=SimpleNamespace(stderr=io.BytesIO(b'private'), wait=lambda **_: 0), bound=object())
        helper.OwnedJob=lambda **_: job
        helper.settle=lambda *_: None
        def build():
            for stage in ('config', 'image'):
                helper.mark(stage+'-enter'); helper.mark(stage+'-done')
            try:
                helper.mark('spawn-enter'); helper.captured_job(); helper.mark('spawn-done')
                helper.mark('wait-enter'); helper.wait_observed(job.process, 1); helper.mark('wait-done')
                helper.mark('job-empty-enter'); helper.mark('job-empty-done')
            finally:
                for stage in ('settlement', 'image-close'):
                    helper.mark(stage+'-enter'); helper.mark(stage+'-done')
        helper.build=build
        with patch.object(control.Capture, 'finish', side_effect=TimeoutError('private')):
            result=control.child_build(helper, ())
        self.assertEqual((result['outcome'], result['cleanup'], result['stderrFlags']),
                         ('unavailable', 'unverified', flags.unavailable()))

    def test_invalid_receipts_and_duplicate_keys_refuse(self):
        self.assertFalse(control.valid({'schema': 'fake'}))
        with self.assertRaises(ValueError): control.unique([('stage','wait'),('stage','wait')])

if __name__ == '__main__': unittest.main()
