"""Portable ordering/refusal controls; no native filesystem claim."""
import importlib.util
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch


def load(chain_type, image_type=object):
    modules={'windows_reader_image':SimpleNamespace(HeldImage=image_type),
             'windows_snapshot':SimpleNamespace(HeldChain=chain_type, INVALID=-1,
                 kernel=SimpleNamespace(CreateFileW=lambda *_: 42),
                 _native_named_identity=lambda *_:(1,2), _same_python_identity=lambda *_:True)}
    spec=importlib.util.spec_from_file_location('held_native_test',Path(__file__).with_name('windows_reader_msvc_held.py'))
    module=importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules,modules): spec.loader.exec_module(module)
    return module

class Held(unittest.TestCase):
    def test_zero_identity_and_partial_failure_close_held_chains(self):
        calls=[]
        class Chain:
            def __init__(self,path):
                self.path=path
                self.held=[(path,1,(1,0 if path=='bad' else 2))]
            def verify(self): calls.append(('verify',self.path))
            def close(self): calls.append(('close',self.path))
        module=load(Chain)
        with self.assertRaises(ValueError): module.HeldDirectories(['good','bad'])
        self.assertEqual(calls,[('close','bad'),('close','good')])
        calls.clear()
        held=module.HeldDirectories(['good'])
        held.close()
        self.assertEqual(calls,[('verify','good'),('close','good')])
    def test_close_attempts_every_chain_after_failure(self):
        calls=[]
        class Chain:
            def __init__(self,path): self.path=path; self.held=[(path,1,(1,2))]
            def verify(self): pass
            def close(self):
                calls.append(self.path)
                if self.path=='last': raise OSError('private')
        module=load(Chain); held=module.HeldDirectories(['first','last'])
        with self.assertRaises(OSError): held.close()
        self.assertEqual(calls,['last','first'])
    def test_held_data_verifies_hash_and_named_identity(self):
        class Chain:
            def verify(self): pass
        module=load(lambda _: None)
        class Data(module.HeldDataFile):
            def __init__(self):
                self.path=Path('/generated'); self.chain=Chain(); self.identity=(1,2,0,1,4)
                self.digest='9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08'
                self.content=b'test'
            def _identity(self): return self.identity
            def _bytes(self, _): return self.content
        held=Data(); held.verify(); held.content=b'evil'
        with self.assertRaises(ValueError): held.verify()
        held.content=b'test'
        with patch.object(module, '_native_named_identity', return_value=(9,9)):
            with self.assertRaises(ValueError): held.verify()

    def test_native_image_digest_is_derived_before_verification(self):
        calls=[]
        class Chain:
            def __init__(self,path): self.held=[(path,1,(1,2))]
            def close(self): calls.append('chain-close')
        class Base:
            def _identity(self): return (1,2,0,1,4)
            def _bytes(self,_): return b'test'
            def verify(self): calls.append((self.machine,self.digest))
            def close(self): calls.append('close')
        module=load(Chain,Base)
        with tempfile.TemporaryDirectory() as tmp:
            path=Path(tmp)/'tool.exe';path.write_bytes(b'test')
            held=module.HeldNativeImage(path,'arm64')
            self.assertEqual(held.digest,'9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08')
            self.assertEqual(calls, [('arm64',held.digest)])

if __name__ == '__main__': unittest.main()
