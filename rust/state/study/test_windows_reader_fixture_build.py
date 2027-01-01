"""Portable build ordering controls; no compiler or native process is run."""
import importlib.util
import os
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

def load():
    modules={'windows_reader_image':types.SimpleNamespace(HeldImage=None),
             'windows_reader_job':types.SimpleNamespace(OwnedJob=None,remaining=lambda deadline: 5)}
    spec=importlib.util.spec_from_file_location('fixture_build_test',Path(__file__).with_name('windows_reader_fixture_build.py'))
    module=importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules,modules):spec.loader.exec_module(module)
    return module

class Build(unittest.TestCase):
    def test_owned_build_uses_private_dirs_and_limited_environment(self):
        module=load();events=[]
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);source=root/'source';source.mkdir();scratch=root
            target=root/'target';build=root/'build';cargo=root/'cargo.exe';home=root/'cargo-home';home.mkdir()
            class Image:
                def __init__(self,*args):events.append('image')
                def bind_process(self,pid):return object()
                def verify(self):events.append('verify')
                def close(self):events.append('image-close')
            class Process:
                def wait(self,timeout):
                    events.append('wait');(target/'debug').mkdir(parents=True)
                    (target/'debug/state-fixture.exe').write_bytes(b'generated')
                    return 0
            class Job:
                def __init__(self,argv,**kwargs):
                    self.bound=object();self.process=Process();events.append(('spawn',argv,kwargs['env']))
                def wait_empty_until(self,handles,deadline):events.append('empty')
            module.HeldImage=Image;module.OwnedJob=Job
            module.settle=lambda job,handles,check:(events.append('settle'),check())
            with patch.dict(os.environ,{'PATH':'safe','PRIVATE_SENTINEL':'secret'},clear=True), \
                    patch.object(module.platform,'machine',return_value='arm64'):
                result=module.build(source,target,build,cargo,'a'*64,home,scratch)
            self.assertEqual(result,target/'debug/state-fixture.exe')
            command=events[1];self.assertEqual(command[1][1:3],['build','--locked'])
            self.assertNotIn('PRIVATE_SENTINEL',command[2])
            self.assertEqual(events[2:],['wait','empty','verify','settle','image-close'])

    def test_existing_target_refuses_before_spawn(self):
        module=load()
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);source=root/'source';source.mkdir();target=root/'target';target.mkdir()
            with self.assertRaises(ValueError):module.build(source,target,root/'build',root/'cargo.exe','a'*64,root/'home',root)

    def test_ancestor_cargo_configuration_refuses_unchanged(self):
        module=load()
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp);source=root/'source';source.mkdir()
            config=root/'.cargo';config.mkdir();entry=config/'config.toml';entry.write_bytes(b'preserve')
            with self.assertRaises(ValueError):module.refuse_ancestor_config(source)
            self.assertEqual(entry.read_bytes(),b'preserve')

    def test_cargo_home_configuration_refuses_unchanged(self):
        module=load()
        with tempfile.TemporaryDirectory() as tmp:
            home=Path(tmp)/'cargo-home';home.mkdir();entry=home/'config';entry.write_bytes(b'preserve')
            with self.assertRaises(ValueError):module.refuse_cargo_home_config(home)
            self.assertEqual(entry.read_bytes(),b'preserve')

if __name__=='__main__':unittest.main()
