import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_msvc_stage as stage
import windows_reader_cargo_flags as flags

class Stage(unittest.TestCase):
    def test_workflow_preserves_pinned_source_and_custody(self):
        root=Path(__file__).resolve().parents[3]
        text=(root/'.github/workflows/retained-windows-msvc-stage.yml').read_text()
        self.assertIn('422a0623f5d19770cecbb1a109f4c0eb5d287edb',text)
        self.assertIn('--rust-digest $env:RL5_RUST_DIGEST',text)
        self.assertLess(text.index('windows_reader_job_control.py |'),text.index('windows_reader_image_control.py |'))
        self.assertLess(text.index('windows_reader_image_control.py |'),text.index('windows_reader_msvc_stage.py --source'))
        self.assertNotIn('windows_reader_fixture_control.py',text)

    def exercise(self, fail=None, broken=False):
        calls=[]
        def action(name, value=None):
            calls.append(name)
            if fail==name: raise ValueError('private')
            return value
        class Item:
            rust_digest='b'*64;values={}
            def verify(self): calls.append('verify')
            def close(self): calls.append('close')
        class Bound:
            def __init__(self, rust_bin, *, discover, directories, image, data):
                discover();directories(['root']);module.construct.construct();module.selection.select()
                directories(['selected'])
                for _ in range(3): image('image','arm64')
                for _ in range(3): data('archive')
                self.rust_digest='b'*64;self.values={};self.verify()
            def verify(self): action('verify')
            def close(self): calls.append('close-bound')
        module=SimpleNamespace(BoundEnvironment=Bound,
                construct=SimpleNamespace(construct=lambda: action('versions')),
                selection=SimpleNamespace(select=lambda: action('selection')))
        observer=stage.Observer()
        if broken: observer.note=lambda _: (_ for _ in ()).throw(OSError('private'))
        helper=SimpleNamespace(ENVIRONMENT=())
        receipt={'schema':'service-lasso.reader-cargo-observation.v1','qualified':False,
                 'outcome':'unavailable','stage':'wait','waitResult':'nonzero',
                 'cleanup':'observed','stderrFlags':flags.unavailable()}
        args=('/s','/t','/b',str(Path.cwd()/'cargo.exe'),'a'*64,'/h','/s')
        with patch.object(stage.control.cargo_observation,'child_build',return_value=receipt):
            result=stage.run(helper,args,'b'*64,lambda *_:action('cargo',Item()),module,
                    lambda:action('discover','vs'),lambda _:action('directories',Item()),
                    lambda *_:action('image',Item()),lambda _:action('data',Item()),observer)
        return result,calls
    def test_fixed_failure_stages_and_cleanup(self):
        for failure,expected in (('cargo','cargo-image'),('discover','discover'),
                                 ('directories','root-directories'),('versions','version-selection'),
                                 ('selection','selection'),('image','compiler-image'),('data','vc-archive'),
                                 ('verify','bound-recheck')):
            with self.subTest(failure=failure):
                result,calls=self.exercise(failure)
                self.assertEqual(result['prerequisiteStage'],expected)
                self.assertEqual(result['outcome'],'unavailable')
                if failure!='cargo': self.assertIn('close',calls)
                self.assertNotIn('private',str(result))
    def test_complete_and_broken_observer(self):
        result,calls=self.exercise()
        self.assertEqual(result['prerequisiteStage'],'complete');self.assertTrue(stage.valid(result))
        self.assertIn('close-bound',calls);self.assertIn('close',calls)
        result,calls=self.exercise(broken=True)
        self.assertEqual(result,stage.unavailable());self.assertIn('close-bound',calls);self.assertIn('close',calls)
    def test_malformed_receipt_refuses(self):
        value=stage.unavailable();value['prerequisiteStage']='private'
        self.assertFalse(stage.valid(value))
        value=stage.unavailable();value['prerequisiteStage']='complete'
        self.assertFalse(stage.valid(value))

if __name__=='__main__':unittest.main()
