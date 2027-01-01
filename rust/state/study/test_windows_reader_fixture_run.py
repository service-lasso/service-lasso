"""Portable create-only sequencing controls; no native reader execution."""
import importlib.util
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import Mock, patch


def load():
    job_module=types.SimpleNamespace(OwnedJob=None,remaining=lambda deadline: 10)
    image_module=types.SimpleNamespace(HeldImage=None)
    snapshot_module=types.SimpleNamespace(HeldChain=None,snapshot=None)
    spec=importlib.util.spec_from_file_location('fixture_run_test',Path(__file__).with_name('windows_reader_fixture_run.py'))
    module=importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules,{'windows_reader_job':job_module,'windows_reader_image':image_module,'windows_snapshot':snapshot_module}):
        spec.loader.exec_module(module)
    return module

class FixtureRun(unittest.TestCase):
    def test_create_only_job_is_drained_and_image_checked(self):
        module=load();events=[]
        class Process:
            def wait(self,timeout):events.append('wait');return 0
        class Job:
            def __init__(self,argv,**kwargs):
                self.process=Process();self.bound=object();events.append(('spawn',argv))
            def wait_empty_until(self,handles,deadline):events.append('empty')
        image=types.SimpleNamespace(path=Path('/generated/image'),bind_process=lambda pid: None,
                                    verify=lambda:events.append('image'))
        module.OwnedJob=Job
        module.settle=lambda job,handles,check: (events.append('settle'),check())
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)/'new'
            module.created(image,root,{'PATH':''})
            self.assertEqual(events[0],('spawn',[str(image.path),str(root),'create']))
            self.assertEqual(events[1:],['wait','empty','image','settle'])

    def test_existing_root_and_nonzero_exit_refuse(self):
        module=load();image=types.SimpleNamespace(path=Path('/generated/image'),bind_process=None,verify=Mock())
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ValueError):module.created(image,Path(tmp),{})
            events=[]
            class Job:
                def __init__(self,*args,**kwargs):self.process=types.SimpleNamespace(wait=lambda timeout:1);self.bound=object()
            module.OwnedJob=Job
            module.settle=lambda job,handles,check:events.append(check)
            with self.assertRaises(ValueError):module.created(image,Path(tmp)/'new',{})
            self.assertEqual(events,[None]);image.verify.assert_not_called()

    def test_generic_comparison_does_not_claim_source_provenance(self):
        module=load()
        class Chain:
            def __init__(self,*args):pass
            def __enter__(self):return self
            def __exit__(self,*args):pass
            def verify(self):pass
        class Image:
            def __init__(self,*args):pass
            def verify(self):pass
            def close(self):pass
        module.HeldChain=Chain;module.HeldImage=Image;module.created=Mock()
        module.snapshot=Mock(return_value={'.':('directory',(1,0,1,16,1,0,0,0,0),'a'*64,None)})
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            result=module.compare(root,root/'current.exe','a'*64,root/'prior.exe','b'*64,module.READERS[0])
        self.assertEqual(result['sourceBinding'],'unverified')
        self.assertNotIn('currentSource',result);self.assertNotIn('priorSource',result)

if __name__=='__main__':unittest.main()
