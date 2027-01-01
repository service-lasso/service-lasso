import ctypes
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from test_windows_reader_image_ctor_detail import module_fixture
import windows_reader_identity_detail as detail

class Info(ctypes.Structure):
    _fields_ = [(name, ctypes.c_uint32) for name in ('attributes','links','index_high','index_low','size_high','size_low')]

class IdentityDetail(unittest.TestCase):
    def test_existing_query_field_classes_and_restoration(self):
        record = dict(outcome='built', cleanup='observed', waitResult='zero', requestedLinker='held-copy')
        for case in ('valid','query-failed','directory','links','zero-index','empty','large'):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as temp:
                path=Path(temp)/'fixture.exe';path.write_bytes(b'generated')
                module=module_fixture(None);module.Info=Info;module.MAX_IMAGE=4
                def query(_handle, ptr):
                    row=ctypes.cast(ptr,ctypes.POINTER(Info)).contents
                    row.attributes=0x10 if case=='directory' else 0
                    row.links=2 if case=='links' else 1
                    row.index_low=0 if case=='zero-index' else 42
                    row.size_low=0 if case=='empty' else 5 if case=='large' else 4
                    return case!='query-failed'
                module.kernel.GetFileInformationByHandle=query
                def identity(_self):
                    row=Info()
                    if not module.kernel.GetFileInformationByHandle(1,ctypes.byref(row)): raise ValueError('private')
                    size=(row.size_high<<32)|row.size_low; index=(row.index_high<<32)|row.index_low
                    if row.attributes & 0x410 or row.links!=1 or not index or not 0<size<=module.MAX_IMAGE: raise ValueError('private')
                    return (1,index)
                module.HeldImage._identity=identity
                with patch.object(detail.base.detail.base.bound,'valid',return_value=True):
                    result=detail.run(record,path,module.HeldImage,module,'arm64')
                self.assertIs(module.HeldImage._identity,identity)
                self.assertIs(module.kernel.GetFileInformationByHandle,query)
                self.assertTrue(detail.valid(result),result)
                fields=result['identityDetail']
                self.assertEqual(fields['query'],'failed' if case=='query-failed' else 'succeeded')
                if case=='directory': self.assertEqual(fields['attributes'],'disallowed')
                if case=='links': self.assertEqual(fields['links'],'other')
                if case=='zero-index': self.assertEqual(fields['index'],'zero')
                if case=='empty': self.assertEqual(fields['size'],'empty')
                if case=='large': self.assertEqual(fields['size'],'over-limit')
                self.assertEqual(result['outcome'],'built' if case=='valid' else 'unavailable')

    def test_invalid_combinations_refuse(self):
        row=detail.unavailable();row['identityDetail']['query']='succeeded'
        self.assertFalse(detail.valid(row))
        row=detail.unavailable();row['identityDetail']['query']='failed';row['identityDetail']['size']='empty'
        self.assertFalse(detail.valid(row))

if __name__=='__main__': unittest.main()
