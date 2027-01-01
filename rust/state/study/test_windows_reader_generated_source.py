import ctypes
import importlib
import sys
import types
import unittest
from unittest.mock import patch

class Time(ctypes.Structure):
    _fields_=[('dwHighDateTime',ctypes.c_uint32),('dwLowDateTime',ctypes.c_uint32)]
class Info(ctypes.Structure):
    _fields_=[(name,ctypes.c_uint32) for name in ('volume','attributes','links','index_high','index_low','size_high','size_low')]+[('written',Time)]

class SourceIdentity(unittest.TestCase):
    def test_only_positive_links_and_other_existing_gates(self):
        for case in ('one','multiple','zero-links','directory','zero-index','empty','large','query-failed'):
            with self.subTest(case=case):
                module=types.ModuleType('windows_reader_image');module.HeldImage=type('HeldImage',(),{})
                module.Info=Info;module.MAX_IMAGE=4
                native=types.ModuleType('windows_reader_msvc_held');native.HeldNativeImage=type('HeldNativeImage',(),{})
                def query(_handle,ptr):
                    row=ctypes.cast(ptr,ctypes.POINTER(Info)).contents
                    row.attributes=0x10 if case=='directory' else 0
                    row.links=0 if case=='zero-links' else 2 if case=='multiple' else 1
                    row.index_low=0 if case=='zero-index' else 9
                    row.size_low=0 if case=='empty' else 5 if case=='large' else 4
                    return case!='query-failed'
                module.kernel=types.SimpleNamespace(GetFileInformationByHandle=query)
                with patch.dict(sys.modules,{'windows_reader_image':module,'windows_reader_msvc_held':native}):
                    sys.modules.pop('windows_reader_generated_source',None)
                    implementation=importlib.import_module('windows_reader_generated_source')
                    value=implementation.GeneratedSource();value.handle=1
                    if case in ('one','multiple'):
                        self.assertEqual(value._identity()[3], 1 if case=='one' else 2)
                    else:
                        with self.assertRaises(ValueError): value._identity()
                    sys.modules.pop('windows_reader_generated_source',None)

if __name__=='__main__': unittest.main()
