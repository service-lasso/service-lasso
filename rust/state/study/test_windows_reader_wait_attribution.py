import io
from pathlib import Path
import subprocess
import unittest
from types import SimpleNamespace
import windows_reader_wait_attribution as control

class WaitAttribution(unittest.TestCase):
    def test_workflow_preserves_current_source_and_custody_gates(self):
        root = Path(__file__).resolve().parents[3]
        text = (root / '.github/workflows/retained-windows-wait-attribution.yml').read_text()
        self.assertIn('422a0623f5d19770cecbb1a109f4c0eb5d287edb', text)
        self.assertIn('aarch64-pc-windows-msvc', text)
        self.assertIn('--cargo-home $attributionCargoHome', text)
        self.assertLess(text.index('windows_reader_job_control.py |'), text.index('windows_reader_image_control.py |'))
        self.assertLess(text.index('windows_reader_image_control.py |'), text.index('windows_reader_wait_attribution.py --source'))
        self.assertNotIn('windows_reader_fixture_control.py', text)

    def test_wait_copy_has_only_call_substitution(self):
        root = Path(__file__).resolve().parent
        source = (root / 'windows_reader_fixture_build_instrumented.py').read_text()
        copy = (root / 'windows_reader_fixture_build_wait.py').read_text()
        self.assertEqual(copy.replace('wait_observed(job.process, remaining(deadline))',
                                      'job.process.wait(timeout=remaining(deadline))'), source)
        self.assertEqual(copy.count('wait_observed(job.process, remaining(deadline))'), 1)

    def test_fixed_wait_categories_and_cleanup(self):
        for observed, expected in ((0, 'zero'), (7, 'nonzero'),
                                   (subprocess.TimeoutExpired('generated', 1), 'timeout'),
                                   (OSError('private'), 'other')):
            with self.subTest(expected=expected):
                helper = SimpleNamespace()
                def build():
                    for stage in ('config', 'image', 'spawn'):
                        helper.mark(stage + '-enter'); helper.mark(stage + '-done')
                    try:
                        helper.mark('wait-enter')
                        def wait(**_):
                            if isinstance(observed, BaseException): raise observed
                            return observed
                        value = helper.wait_observed(SimpleNamespace(wait=wait), 1)
                        if value != 0: raise ValueError('private')
                        helper.mark('wait-done'); helper.mark('job-empty-enter'); helper.mark('job-empty-done')
                    finally:
                        for stage in ('settlement', 'image-close'):
                            helper.mark(stage + '-enter'); helper.mark(stage + '-done')
                helper.build = build
                sink = io.StringIO()
                code = control.child_build(helper, (), sink)
                receipt = control.project(sink.getvalue().encode(), code)
                self.assertEqual(receipt['waitResult'], expected)
                self.assertEqual(receipt['cleanup'], 'observed')
                self.assertNotIn('private', str(receipt))
                self.assertEqual(receipt['outcome'], 'built' if expected == 'zero' else 'unavailable')

    def test_bad_wait_markers_refuse(self):
        prefix = b'config-enter\nconfig-done\nimage-enter\nimage-done\nspawn-enter\nspawn-done\nwait-enter\n'
        cleanup = b'settlement-enter\nsettlement-done\nimage-close-enter\nimage-close-done\nfailed\n'
        for payload in (prefix + b'wait-result-zero\n' + cleanup,
                        prefix + b'wait-result-nonzero\nwait-result-other\n' + cleanup,
                        b'wait-result-nonzero\n' + prefix + cleanup,
                        prefix + b'wait-result-private\n' + cleanup):
            self.assertEqual(control.project(payload, 1)['waitResult'], 'unavailable')

if __name__ == '__main__': unittest.main()
