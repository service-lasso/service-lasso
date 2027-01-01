import os
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import windows_reader_cargo_flags as flags
import windows_reader_msvc_control as control

class Control(unittest.TestCase):
    def test_workflow_pins_source_and_custody_before_build(self):
        root=Path(__file__).resolve().parents[3]
        text=(root/'.github/workflows/retained-windows-msvc-control.yml').read_text()
        self.assertIn('422a0623f5d19770cecbb1a109f4c0eb5d287edb',text)
        self.assertIn('aarch64-pc-windows-msvc',text)
        self.assertLess(text.index('windows_reader_job_control.py |'),text.index('windows_reader_image_control.py |'))
        self.assertLess(text.index('windows_reader_image_control.py |'),text.index('windows_reader_msvc_control.py --source'))
        self.assertNotIn('windows_reader_fixture_control.py',text)
        self.assertIn('--cargo-home $attributionCargoHome',text)
        self.assertIn('--rust-digest $env:RL5_RUST_DIGEST',text)
        self.assertLess(text.index('windows_reader_rust_record.py --digest'),text.index('windows_reader_msvc_control.py --source'))

    def test_helper_diff_is_only_environment_projection(self):
        root=Path(__file__).resolve().parent
        prior=(root/'windows_reader_fixture_build_stderr.py').read_text()
        candidate=(root/'windows_reader_fixture_build_msvc.py').read_text()
        old='    env={key:os.environ[key] for key in ENVIRONMENT if key in os.environ}\n'
        new='    env=msvc_environment()\n'
        self.assertEqual(candidate.count(new),1)
        self.assertEqual(candidate.replace(new,old),prior)
    def test_held_rechecks_and_fixed_env_before_build(self):
        calls=[]
        class Item:
            values={'selected':'internal'}; rust_digest='b'*64
            def verify(self): calls.append('verify')
            def close(self): calls.append('close')
        helper=SimpleNamespace(ENVIRONMENT=('PATH',))
        result={'schema':'service-lasso.reader-cargo-observation.v1','qualified':False,
                'outcome':'unavailable','stage':'wait','waitResult':'nonzero',
                'cleanup':'observed','stderrFlags':flags.unavailable()}
        def build(module,_):
            self.assertEqual(module.msvc_environment(),{'PATH':'fixed'})
            calls.append('build'); return dict(result)
        arguments=('/source','/target','/build',str(Path.cwd()/'cargo.exe'),'0'*64,'/home','/scratch')
        with patch.dict(os.environ,{'PATH':'private','TOKEN':'secret'},clear=True), \
             patch.object(control.construct,'compose',return_value={'PATH':'fixed'}) as compose, \
             patch.object(control.cargo_observation,'child_build',side_effect=build):
            value=control.run_bound(helper,arguments,'b'*64,lambda *_:Item(),lambda *_:Item())
        self.assertEqual(value['selectedInputs'],'held-and-rechecked')
        self.assertEqual(value['cleanup'],'observed')
        self.assertTrue(control.valid(value))
        self.assertNotIn('secret',str(value)); self.assertEqual(compose.call_count,1)
        self.assertEqual(calls,['verify','verify','build','verify','verify','close','close'])
    def test_changed_input_or_close_failure_never_succeeds(self):
        class Item:
            values={}; rust_digest='b'*64
            def __init__(self,fail=False): self.fail=fail; self.checks=0
            def verify(self):
                self.checks+=1
                if self.fail and self.checks==2: raise ValueError('private')
            def close(self): pass
        helper=SimpleNamespace(ENVIRONMENT=())
        result={'outcome':'built','stage':'job-empty','waitResult':'zero','cleanup':'observed','stderrFlags':flags.unavailable()}
        args=('/s','/t','/b',str(Path.cwd()/'cargo.exe'),'a'*64,'/h','/s')
        with patch.object(control.cargo_observation,'child_build',return_value=result):
            value=control.run_bound(helper,args,'b'*64,lambda *_:Item(),lambda *_:Item(True))
        self.assertEqual(value,control.unavailable())
        class CloseFail(Item):
            def close(self): raise OSError('private')
        with patch.object(control.cargo_observation,'child_build',return_value=result):
            value=control.run_bound(helper,args,'b'*64,lambda *_:CloseFail(),lambda *_:Item())
        self.assertEqual(value,control.unavailable())
    def test_rust_digest_mismatch_refuses_before_build(self):
        class Item:
            values={};rust_digest='b'*64
            def verify(self): pass
            def close(self): pass
        helper=SimpleNamespace(ENVIRONMENT=())
        args=('/s','/t','/b',str(Path.cwd()/'cargo.exe'),'a'*64,'/h','/s')
        with patch.object(control.cargo_observation,'child_build') as build:
            value=control.run_bound(helper,args,'c'*64,lambda *_:Item(),lambda *_:Item())
        build.assert_not_called();self.assertEqual(value,control.unavailable())

    def test_inconsistent_and_duplicate_receipts_refuse(self):
        value=control.unavailable();value['outcome']='built'
        self.assertFalse(control.valid(value))
        with self.assertRaises(ValueError): control.cargo_observation.unique([('schema','a'),('schema','b')])

if __name__ == '__main__': unittest.main()
