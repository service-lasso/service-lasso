from pathlib import Path
import unittest
from unittest.mock import patch
import windows_reader_phase_detail as detail

class Image:
    def __init__(self): self.path=Path('/generated/image')
    def bind_process(self,*_): pass
    def verify(self): pass
    def close(self): pass

class Chain:
    def __enter__(self): return self
    def __exit__(self,*_): return False
    def verify(self): pass

class PhaseDetail(unittest.TestCase):
    def kwargs(self,creator=lambda *_:None):
        return dict(image_factory=lambda *_:Image(),chain_factory=lambda *_:Chain(),snapshotter=lambda *_:{},
                    creator=creator,job_factory=None,remaining=None,settle=None)
    def test_first_failure_is_fixed_and_originals_restored(self):
        before=(detail.runner.seed,detail.runner.shape,detail.runner.inspect,detail.runner.policy.response,detail.runner.policy.snapshots)
        def fake(*_args,**kw):
            image=kw['image_factory']('/image','a','arm64')
            with kw['chain_factory']('/root') as held:
                held.verify()
                try: kw['creator'](image,Path('/root/candidate'),{})
                finally:
                    image.close()
        def failed(*_): raise ValueError('private')
        with patch.object(detail.runner,'run',side_effect=fake):
            result=detail.observe((),**self.kwargs(failed))
        self.assertEqual(result['failurePhase'],'candidate');self.assertEqual(result['failureStage'],'create')
        self.assertEqual(result['cleanup'],'unverified');self.assertTrue(detail.valid(result))
        self.assertEqual(before,(detail.runner.seed,detail.runner.shape,detail.runner.inspect,detail.runner.policy.response,detail.runner.policy.snapshots))
        self.assertNotIn('private',str(result))

    def test_success_requires_complete_result_and_first_failure_survives_close(self):
        phases=[dict(phase=p,outcome='opened' if p in detail.control.OPEN else 'refused',snapshot='matched') for p in detail.runner.PHASES]
        complete=dict(schema=detail.control.SCHEMA,qualified=False,sourceBinding='unverified',outcome='matched',fixture='retained',phases=phases)
        with patch.object(detail.runner,'run',return_value=complete): result=detail.observe((),**self.kwargs())
        self.assertEqual(result['outcome'],'matched');self.assertEqual(result['cleanup'],'observed');self.assertTrue(detail.valid(result))
        class BrokenClose(Image):
            def close(self): raise ValueError('cleanup private')
        def fake(*_a,**kw):
            image=kw['image_factory']('/image','a','arm64')
            try: kw['creator'](image,Path('/root/ordinary'),{})
            finally: image.close()
        def broken_create(*_): raise ValueError('primary private')
        kwargs=self.kwargs(broken_create);kwargs['image_factory']=lambda *_:BrokenClose()
        with patch.object(detail.runner,'run',side_effect=fake): result=detail.observe((),**kwargs)
        self.assertEqual(result['failureStage'],'create');self.assertEqual(result['failurePhase'],'ordinary')
        self.assertEqual(result['cleanup'],'unverified');self.assertNotIn('private',str(result))

    def test_setup_and_invalid_success_are_unavailable(self):
        for fake in (lambda *_a,**_k: (_ for _ in ()).throw(ValueError('private')),lambda *_a,**_k: {}):
            with patch.object(detail.runner,'run',side_effect=fake): result=detail.observe((),**self.kwargs())
            self.assertEqual(result['outcome'],'unavailable');self.assertEqual(result['cleanup'],'unverified')
            self.assertIn(result['failureStage'],('setup','result'));self.assertTrue(detail.valid(result))
        value=detail.unavailable();value['failureStage']='private';self.assertFalse(detail.valid(value))

    def test_wrapped_stage_failures_remain_first(self):
        for stage_name in ('seed','shape','snapshot-before','snapshot-after','inspect','response','compare'):
            def bad(*_a,**_k): raise ValueError('private')
            def fake(*_a,**kw):
                kw['creator'](Image(),Path('/root/ordinary'),{})
                if stage_name=='seed': detail.runner.seed('/root/ordinary')
                if stage_name=='shape': detail.runner.shape('/root/ordinary','ordinary')
                if stage_name in ('snapshot-before','snapshot-after'):
                    if stage_name=='snapshot-after': kw['snapshotter']('/root/ordinary')
                    kw['snapshotter']('/root/ordinary')
                if stage_name=='inspect': detail.runner.inspect(None,None,None,None,None,None)
                if stage_name=='response': detail.runner.policy.response('ordinary',0,b'',b'')
                if stage_name=='compare': detail.runner.policy.snapshots('ordinary',{}, {'unexpected':1})
                return {}
            kwargs=self.kwargs()
            if stage_name=='snapshot-before': kwargs['snapshotter']=bad
            if stage_name=='snapshot-after':
                counter=[]
                def second(*_):
                    counter.append(1)
                    if len(counter)==2: raise ValueError('private')
                    return {}
                kwargs['snapshotter']=second
            patches=[]
            if stage_name in ('seed','shape','inspect'): patches.append(patch.object(detail.runner,stage_name,side_effect=bad))
            with self.subTest(stage=stage_name):
                with patch.object(detail.runner,'run',side_effect=fake):
                    if patches:
                        with patches[0]: result=detail.observe((),**kwargs)
                    else: result=detail.observe((),**kwargs)
                self.assertEqual(result['failurePhase'],'ordinary');self.assertEqual(result['failureStage'],stage_name)
                self.assertTrue(detail.valid(result));self.assertNotIn('private',str(result))

if __name__=='__main__': unittest.main()
