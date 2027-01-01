import hashlib
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_generated_copy as copy

class Chain:
    def __init__(self, paths): self.closed=False
    def verify(self):
        if self.closed: raise ValueError('closed')
    def close(self): self.closed=True

class Image:
    rows=[]; fail_close=False
    def __init__(self,path,digest,machine):
        self.path=Path(path);self.digest=digest;self.closed=False
        st=self.path.stat();self.identity=(st.st_dev,st.st_ino,0,1,st.st_size,0,0)
        Image.rows.append(self)
        self.verify()
    def _bytes(self,size): return self.path.read_bytes()
    def verify(self):
        if self.closed or hashlib.sha256(self.path.read_bytes()).hexdigest()!=self.digest: raise ValueError('changed')
    def close(self):
        self.closed=True
        if self.fail_close: raise ValueError('private')

class Source(Image):
    def __init__(self,path,machine):
        digest=hashlib.sha256(Path(path).read_bytes()).hexdigest()
        super().__init__(path,digest,machine); self.identity=(*self.identity[:3],2,*self.identity[4:])

def writer_identity(writer):
    st=os.fstat(writer.fileno());return st.st_dev,st.st_ino

class GeneratedCopy(unittest.TestCase):
    def setUp(self): Image.rows=[];Image.fail_close=False;Source.fail_close=False
    def fixture(self,temp):
        root=Path(temp);target=root/'target';(target/'debug').mkdir(parents=True)
        (target/'debug'/'state-fixture.exe').write_bytes(b'generated')
        record=dict(outcome='built',cleanup='observed',waitResult='zero',requestedLinker='held-copy')
        return root,target,record
    def test_distinct_held_copy_and_refusal_of_reuse(self):
        with tempfile.TemporaryDirectory() as temp:
            root,target,record=self.fixture(temp)
            with patch.object(copy.bound,'valid',return_value=True):
                result=copy.create(record,target,root,Chain,Source,Image,writer_identity,'arm64')
                self.assertEqual(result['sourceLinks'],'multiple')
                self.assertEqual(result['imageSha256'],hashlib.sha256(b'generated').hexdigest())
                self.assertEqual((root/'rl5-state-image'/'state-fixture.exe').read_bytes(),b'generated')
                self.assertTrue(all(row.closed for row in Image.rows))
                self.assertEqual(copy.create(record,target,root,Chain,Source,Image,writer_identity,'arm64'),copy.unavailable())
    def test_copy_output_alone_exposes_no_build_or_source_claim(self):
        with tempfile.TemporaryDirectory() as temp:
            root,target,_record=self.fixture(temp)
            evidence=copy.copy_output(target,root,Chain,Source,Image,writer_identity,'arm64')
            self.assertEqual(evidence,('multiple',hashlib.sha256(b'generated').hexdigest()))
            self.assertTrue(all(row.closed for row in Image.rows))

    def test_rejected_source_chain_precedes_any_path_open(self):
        with tempfile.TemporaryDirectory() as temp:
            root,target,record=self.fixture(temp)
            def refused(*_args): raise ValueError('redirected ancestor')
            with patch.object(copy.bound,'valid',return_value=True), patch.object(Path,'open',side_effect=AssertionError('unexpected read')):
                self.assertEqual(copy.create(record,target,root,Chain,refused,Image,writer_identity,'arm64'),copy.unavailable())

    def test_wrong_writer_invalid_receipt_and_close_refuse(self):
        for mode in ('writer','receipt','close'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                root,target,record=self.fixture(temp)
                Image.fail_close=(mode=='close')
                with patch.object(copy.bound,'valid',return_value=(mode!='receipt')):
                    result=copy.create(record,target,root,Chain,Source,Image,
                                       (lambda _: (0,0)) if mode=='writer' else writer_identity,'arm64')
                self.assertEqual(result,copy.unavailable())
                Image.fail_close=False

if __name__=='__main__': unittest.main()
