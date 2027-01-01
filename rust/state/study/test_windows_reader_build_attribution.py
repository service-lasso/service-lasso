import importlib.util
import sys
import re
from pathlib import Path
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_build_attribution as attribution

def load_helper():
    modules = {"windows_reader_image": SimpleNamespace(HeldImage=None),
               "windows_reader_job": SimpleNamespace(OwnedJob=None, remaining=lambda _: 5)}
    spec = importlib.util.spec_from_file_location("instrumented_test", Path(__file__).with_name("windows_reader_fixture_build_instrumented.py"))
    module = importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules, modules): spec.loader.exec_module(module)
    return module

class Attribution(unittest.TestCase):
    def test_workflow_uses_dedicated_cargo_home(self):
        root = Path(__file__).resolve().parents[3]
        text = (root / '.github/workflows/retained-windows-build-attribution.yml').read_text()
        self.assertIsNone(re.search(r'\$home\b', text, re.IGNORECASE))
        self.assertIn('$attributionCargoHome = Join-Path', text)
        self.assertIn('--cargo-home $attributionCargoHome', text)
        self.assertLess(text.index('windows_reader_job_control.py |'), text.index('windows_reader_image_control.py |'))
        self.assertLess(text.index('windows_reader_image_control.py |'), text.index('windows_reader_build_attribution.py --source'))

    def test_closed_stage_and_cleanup(self):
        raw = b'config-enter\nconfig-done\nimage-enter\nimage-done\nspawn-enter\nfailed\n'
        self.assertEqual(attribution.project(raw, 1)['stage'], 'spawn')
        self.assertEqual(attribution.project(raw, 1)['cleanup'], 'unverified')
        for invalid in (raw + raw, b'config-enter\nunknown\nfailed\n', raw[:-1], b''):
            self.assertEqual(attribution.project(invalid, 1)['stage'], 'unavailable')

    def test_complete_and_failure_sequences(self):
        primary = [f'{stage}-{state}' for stage in attribution.PRIMARY for state in ('enter', 'done')]
        cleanup = [f'{stage}-{state}' for stage in attribution.CLEANUP for state in ('enter', 'done')]
        def payload(events, final): return ('\n'.join(events + [final]) + '\n').encode()
        self.assertEqual(attribution.project(payload(primary + cleanup, 'returned'), 0)['outcome'], 'built')
        interrupted = primary[:7] + cleanup
        self.assertEqual(attribution.project(payload(interrupted, 'failed'), 1)['stage'], 'wait')
        self.assertEqual(attribution.project(payload(interrupted, 'failed'), 1)['cleanup'], 'observed')
        for events in (primary + cleanup + ['wait-enter'], primary + cleanup[:-1],
                       ['config-done'], primary + cleanup + ['bogus']):
            self.assertEqual(attribution.project(payload(events, 'returned'), 0)['outcome'], 'unavailable')
        self.assertEqual(attribution.project(payload(primary + cleanup, 'returned'), 1)['stage'], 'unavailable')
        self.assertEqual(attribution.project(b'x' * 1025 + b'\n', 1)['stage'], 'unavailable')

    def test_broken_sink_does_not_interrupt_settlement_or_close(self):
        calls = []
        helper = load_helper()
        class Sink:
            def write(self, _): raise OSError('broken')
            def flush(self): pass
        class Image:
            def __init__(self, *_): pass
            def bind_process(self, *_): pass
            def verify(self): pass
            def close(self): calls.append('close')
        job = SimpleNamespace(process=SimpleNamespace(wait=lambda **_: 0), bound=object(),
                              wait_empty_until=lambda *_: None)
        with patch.object(helper.Path, 'is_absolute', return_value=True), \
             patch.object(helper.Path, 'is_dir', return_value=True), \
             patch.object(helper.Path, 'is_symlink', return_value=False), \
             patch.object(helper.Path, 'exists', return_value=False), \
             patch.object(helper.Path, 'resolve', return_value=helper.Path('/scratch')), \
             patch.object(helper.platform, 'machine', return_value='arm64'), \
             patch.object(helper, 'refuse_ancestor_config'), \
             patch.object(helper, 'refuse_cargo_home_config'), \
             patch.object(helper, 'HeldImage', Image), \
             patch.object(helper, 'OwnedJob', return_value=job), \
             patch.object(helper, 'settle', side_effect=lambda *_: calls.append('settle')):
            code = attribution.child_build(helper, ('/source', '/scratch/target', '/scratch/build',
                '/cargo', '0'*64, '/scratch/home', '/scratch'), Sink())
        self.assertEqual(code, 1)
        self.assertEqual(calls, ['settle', 'close'])

if __name__ == '__main__': unittest.main()
