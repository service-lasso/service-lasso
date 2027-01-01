import ctypes
from ctypes import wintypes
import importlib
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch
import windows_reader_private_seed as orchestrator
import windows_reader_private_phase as phase

class Info(ctypes.Structure):
    _fields_=[('attributes',wintypes.DWORD),('created',wintypes.FILETIME),('accessed',wintypes.FILETIME),
              ('written',wintypes.FILETIME),('volume',wintypes.DWORD),('size_high',wintypes.DWORD),('size_low',wintypes.DWORD),
              ('links',wintypes.DWORD),('index_high',wintypes.DWORD),('index_low',wintypes.DWORD)]
class Attributes(ctypes.Structure):
    _fields_=[('length',wintypes.DWORD),('descriptor',ctypes.c_void_p),('inherit',wintypes.BOOL)]

class Fn:
    def __init__(self,fn):self.fn=fn
    def __call__(self,*a):return self.fn(*a)

class FakeNative:
    def __init__(self,mode):
        self.mode=mode;self.data={};self.paths={};self.next=10;self.closed=[];self.frees=0;self.parent_security=0
        self.sid=ctypes.create_string_buffer(b'owner123');self.acl=ctypes.create_string_buffer(b'\x02\x00\x08\x00\x00\x00\x00\x00');self.sd=ctypes.create_string_buffer(b'descriptor')
        self.kernel=types.SimpleNamespace(**{name:Fn(fn) for name,fn in {
            'CreateFileW':self.create,'WriteFile':self.write,'FlushFileBuffers':lambda *_:mode!='flush',
            'GetFileInformationByHandle':self.info,'ReadFile':self.read,'SetFilePointerEx':lambda *_:mode!='seek',
            'CloseHandle':self.close,'LocalFree':self.free}.items()})
        self.security=types.SimpleNamespace(**{name:Fn(fn) for name,fn in {
            'GetSecurityInfo':self.security_info,'IsValidSid':lambda *_:mode!='sid',
            'GetLengthSid':lambda *_:8,'IsValidAcl':lambda *_:mode!='acl'}.items()})
    def create(self,path,access,share,attrs,disposition,flags,_template):
        if self.mode=='create':return -1
        if (access,share,disposition,flags)!=(0xC0000000,1,1,0x00200080) or not attrs:raise AssertionError('native arguments')
        supplied=ctypes.cast(attrs,ctypes.POINTER(Attributes)).contents
        if supplied.length!=ctypes.sizeof(Attributes) or supplied.descriptor!=ctypes.addressof(self.sd) or supplied.inherit:raise AssertionError('security attributes')
        h=self.next;self.next+=1;self.data[h]=b'';self.paths[Path(path).name]=h;return h
    def write(self,h,buf,size,count,_):
        if self.mode=='write':return False
        self.data[h]=ctypes.string_at(buf,size);ctypes.cast(count,ctypes.POINTER(wintypes.DWORD))[0]=size-(self.mode=='short-write');return True
    def info(self,h,ptr):
        if self.mode=='identity':return False
        row=ctypes.cast(ptr,ctypes.POINTER(Info)).contents;row.volume=7;row.index_low=h;row.links=2 if self.mode=='links' else 1
        row.attributes=0x400 if self.mode=='reparse' else 0;row.size_low=len(self.data[h]);return True
    def read(self,h,buf,size,count,_):
        if self.mode=='read':return False
        data=self.data[h] if self.mode!='bytes' else b'x'*len(self.data[h])
        ctypes.memmove(buf,data,len(data));ctypes.cast(count,ctypes.POINTER(wintypes.DWORD))[0]=len(data)-(self.mode=='short-read');return True
    def close(self,h):self.closed.append(h);return self.mode!='close'
    def free(self,_):self.frees+=1;return 1 if self.mode=='free' else None
    def security_info(self,h,_object,_flags,owner,_group,dacl,_sacl,sd):
        if h==99:
            self.parent_security+=1
            if self.mode=='descriptor-change' and self.parent_security>1:self.acl[4]=b'\x01'
        for ptr,value in ((owner,self.sid),(dacl,self.acl),(sd,self.sd)):
            ctypes.cast(ptr,ctypes.POINTER(ctypes.c_void_p))[0]=ctypes.addressof(value)
        return 5 if self.mode=='security' else 0

class NativeSeed(unittest.TestCase):
    def execute(self,mode,phase_name=None):
        fake=FakeNative(mode);self.last=fake;snapshot=types.ModuleType('windows_snapshot')
        class Chain:
            def __init__(self,path):self.held=[(path,99,(7,9))];self.closed=False
            def verify(self):
                if mode=='parent-change':raise ValueError('private')
            def close(self):self.closed=True
        snapshot.HeldChain=Chain;snapshot.Info=Info;snapshot.INVALID=-1;snapshot.kernel=fake.kernel;snapshot.security_api=fake.security
        def named(path,_directory):
            if mode=='named-change':return (7,999)
            return (7,fake.paths[path.name])
        snapshot._native_named_identity=named
        with patch.dict(sys.modules,{'windows_snapshot':snapshot}):
            sys.modules.pop('windows_reader_private_seed_native',None)
            native=importlib.import_module('windows_reader_private_seed_native')
            try:
                with tempfile.TemporaryDirectory() as temp:
                    if phase_name is None:orchestrator.create(Path(temp).resolve(),native.Backend)
                    else:phase.create(Path(temp).resolve(),phase_name,native.Backend)
            finally:sys.modules.pop('windows_reader_private_seed_native',None)
        return fake
    def test_delegates_expected_native_calls_and_closes(self):
        fake=self.execute('valid');self.assertEqual(fake.closed,[11,10]);self.assertGreaterEqual(fake.frees,5)
    def test_each_phase_closes_every_created_writer(self):
        for name in phase.PHASES:
            with self.subTest(phase=name):
                fake=self.execute('valid',name)
                self.assertEqual(len(fake.closed),len(phase.files(name)))
                self.assertEqual(set(fake.paths),set(phase.files(name)))

    def test_close_failure_attempts_both_held_writers(self):
        with self.assertRaises(ValueError):self.execute('close')
        self.assertEqual(self.last.closed,[11,10])

    def test_native_failures_never_succeed(self):
        for mode in ('create','write','short-write','flush','identity','links','reparse','read','short-read','bytes',
                     'named-change','close','free','security','sid','acl','seek','parent-change','descriptor-change'):
            with self.subTest(mode=mode),self.assertRaises(ValueError):self.execute(mode)

if __name__=='__main__':unittest.main()
