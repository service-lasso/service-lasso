import ctypes
import importlib
import sys
import tempfile
from pathlib import Path
import types
import unittest
from unittest.mock import patch

class Time(ctypes.Structure):
    _fields_=[('dwHighDateTime',ctypes.c_uint32),('dwLowDateTime',ctypes.c_uint32)]
class Info(ctypes.Structure):
    _fields_=[(name,ctypes.c_uint32) for name in ('volume','attributes','links','index_high','index_low','size_high','size_low')]+[('written',Time)]

class SourceIdentity(unittest.TestCase):
    def test_constructor_named_identity_and_cleanup(self):
        for case in ('valid','named-mismatch','invalid-image','named-close-failure'):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as temp:
                path=Path(temp)/'state-fixture.exe';path.write_bytes(b'generated')
                module=types.ModuleType('windows_reader_image');module.Info=Info;module.MAX_IMAGE=1024;module.INVALID=-1
                def validate(data,digest,machine):
                    if case=='invalid-image': raise ValueError('private')
                    self.assertEqual(data,b'generated');self.assertEqual(machine,'arm64')
                module.validate=validate
                class Base:
                    def _bytes(self,size): return self.path.read_bytes()
                    def close(self):
                        self.handle=None
                        if self.chain is not None: self.chain.close();self.chain=None
                native=types.ModuleType('windows_reader_msvc_held');native.HeldNativeImage=Base
                class Chain:
                    def __init__(self,_path): self.held=[(None,None,(7,9))];self.closed=False
                    def verify(self):
                        if self.closed: raise ValueError('private')
                    def close(self): self.closed=True
                snapshot=types.ModuleType('windows_snapshot');snapshot.HeldChain=Chain;snapshot._same_python_identity=lambda *_:True
                opens=[]
                def opened(_path,access,*_):
                    opens.append(access);return 11 if access==0x80000080 else 12
                def query(handle,ptr):
                    row=ctypes.cast(ptr,ctypes.POINTER(Info)).contents
                    row.volume=7;row.links=2;row.index_low=10 if handle==12 and case=='named-mismatch' else 9;row.size_low=9
                    return True
                module.kernel=types.SimpleNamespace(CreateFileW=opened,GetFileInformationByHandle=query,
                    CloseHandle=lambda _h: case!='named-close-failure')
                with patch.dict(sys.modules,{'windows_reader_image':module,'windows_reader_msvc_held':native,'windows_snapshot':snapshot}):
                    sys.modules.pop('windows_reader_generated_source',None)
                    implementation=importlib.import_module('windows_reader_generated_source')
                    if case=='valid':
                        held=implementation.GeneratedSource(path,'arm64');held.verify();self.assertEqual(held.identity[3],2);held.close()
                        self.assertIn(0x80000080,opens);self.assertIn(0x80,opens)
                    else:
                        with self.assertRaises(ValueError): implementation.GeneratedSource(path,'arm64')
                    sys.modules.pop('windows_reader_generated_source',None)

    def test_only_positive_links_and_other_existing_gates(self):
        for case in ('one','multiple','zero-links','directory','zero-index','empty','large','query-failed'):
            with self.subTest(case=case):
                module=types.ModuleType('windows_reader_image');module.HeldImage=type('HeldImage',(),{})
                module.Info=Info;module.MAX_IMAGE=4;module.INVALID=-1;module.validate=lambda *_: None
                native=types.ModuleType('windows_reader_msvc_held');native.HeldNativeImage=type('HeldNativeImage',(),{})
                def query(_handle,ptr):
                    row=ctypes.cast(ptr,ctypes.POINTER(Info)).contents
                    row.attributes=0x10 if case=='directory' else 0
                    row.links=0 if case=='zero-links' else 2 if case=='multiple' else 1
                    row.index_low=0 if case=='zero-index' else 9
                    row.size_low=0 if case=='empty' else 5 if case=='large' else 4
                    return case!='query-failed'
                module.kernel=types.SimpleNamespace(GetFileInformationByHandle=query,CreateFileW=lambda *_:1,CloseHandle=lambda *_:True)
                snapshot=types.ModuleType('windows_snapshot');snapshot.HeldChain=object;snapshot._same_python_identity=lambda *_:True
                with patch.dict(sys.modules,{'windows_reader_image':module,'windows_reader_msvc_held':native,'windows_snapshot':snapshot}):
                    sys.modules.pop('windows_reader_generated_source',None)
                    implementation=importlib.import_module('windows_reader_generated_source')
                    value=implementation.GeneratedSource.__new__(implementation.GeneratedSource);value.handle=1
                    if case in ('one','multiple'):
                        self.assertEqual(value._identity()[3], 1 if case=='one' else 2)
                    else:
                        with self.assertRaises(ValueError): value._identity()
                    if case in ('one','multiple'):
                        self.assertEqual(implementation.named_identity('generated'),(0,9))
                        module.kernel.CloseHandle=lambda *_:False
                        with self.assertRaises(ValueError): implementation.named_identity('generated')
                    elif case in ('zero-links','directory','zero-index','query-failed'):
                        with self.assertRaises(ValueError): implementation.named_identity('generated')
                    sys.modules.pop('windows_reader_generated_source',None)

if __name__=='__main__': unittest.main()
