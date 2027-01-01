from pathlib import Path
import tempfile
import unittest
import windows_reader_private_seed as seed

class FakeDescriptor:
    def __init__(self, backend): self.backend=backend;self.key=(b'owner',b'dacl' if backend.mode!='descriptor-change' or backend.descriptors==0 else b'changed');backend.descriptors+=1
    def __enter__(self):return self
    def __exit__(self,*_):self.backend.events.append('descriptor-close')

class FakeFile:
    def __init__(self,backend,name,raw):self.backend,self.name,self.raw=backend,name,raw
    def __enter__(self):return self
    def __exit__(self,*_):
        self.backend.events.append('close-'+self.name)
        if self.backend.mode=='close-failure':raise ValueError('private')
    def verify(self,raw,key):
        self.backend.events.append('verify-'+self.name)
        if self.backend.mode in ('file-change','security-change') or raw!=self.raw or key!=(b'owner',b'dacl'):raise ValueError('private')

class FakeParent:
    def __init__(self,backend,path):self.backend,self.path=backend,path
    def __enter__(self):return self
    def __exit__(self,*_):self.backend.events.append('parent-close')
    def descriptor(self):return FakeDescriptor(self.backend)
    def verify(self):
        self.backend.events.append('parent-verify')
        if self.backend.mode=='parent-change':raise ValueError('private')
    def create(self,name,raw,descriptor):
        self.backend.events.append('create-'+name)
        expected=getattr(self.backend,'expected',{'state.json':seed.RAW,'accepted.json':seed.RAW})
        if name not in expected or raw!=expected[name]:raise ValueError('private')
        if self.backend.mode=='existing':raise FileExistsError('private')
        return FakeFile(self.backend,name,raw)

class Backend:
    def __init__(self,mode='valid'):self.mode=mode;self.events=[];self.descriptors=0
    def parent(self,path):self.events.append('parent-open');return FakeParent(self,path)

class PrivateSeed(unittest.TestCase):
    def test_two_fixed_files_and_rechecks(self):
        with tempfile.TemporaryDirectory() as temp:
            backend=Backend();seed.create(Path(temp),backend)
            self.assertEqual([x for x in backend.events if x.startswith('create-')],['create-state.json','create-accepted.json'])
            self.assertEqual(backend.events.count('verify-state.json'),2);self.assertEqual(backend.events.count('verify-accepted.json'),2)
            self.assertEqual(backend.events.count('descriptor-close'),2);self.assertEqual(backend.events[-1],'parent-close')
    def test_substitution_security_and_cleanup_fail_closed(self):
        for mode in ('descriptor-change','file-change','security-change','parent-change','existing','close-failure'):
            with self.subTest(mode=mode),tempfile.TemporaryDirectory() as temp:
                backend=Backend(mode)
                with self.assertRaises(ValueError if mode!='existing' else FileExistsError):seed.create(Path(temp),backend)
                self.assertEqual(backend.events[-1],'parent-close')
        with self.assertRaises(ValueError):seed.create('relative',Backend())

if __name__=='__main__':unittest.main()
