import unittest
from types import SimpleNamespace
from unittest.mock import patch
import windows_reader_msvc_linker_compare as compare
BOUND=SimpleNamespace(BoundEnvironment=type("Bound",(),{}),construct=object(),selection=object())

class Comparison(unittest.TestCase):
    def test_cases_only_change_requested_flag_and_restore(self):
        seen=[]
        for case in ('default','lld-link'):
            def original(*_args,**_kwargs): seen.append(helper.msvc_environment());return 'same'
            helper=SimpleNamespace(build=original)
            def fake(*_args):
                helper.msvc_environment=lambda:{'PATH':'constructed','LIB':'fixed'}
                self.assertEqual(helper.build(),'same')
                return compare.base.unavailable()
            with patch.object(compare.base,'run',side_effect=fake):
                value=compare.run(case,helper,(),None,None,BOUND,None,None,None,None,None,None,None)
            self.assertIs(helper.build,original);self.assertTrue(compare.valid(value,case))
        self.assertEqual(seen[0],{'PATH':'constructed','LIB':'fixed'})
        self.assertEqual(seen[1],{'PATH':'constructed','LIB':'fixed','RUSTFLAGS':compare.FLAG})
    def test_rejects_ambient_flags_and_restores_on_failure(self):
        original=lambda:helper.msvc_environment()
        helper=SimpleNamespace(build=original)
        def fake(*_args):
            env=lambda:{'RUSTFLAGS':'foreign'};helper.msvc_environment=env
            with self.assertRaises(ValueError): helper.build()
            self.assertIs(helper.msvc_environment,env)
            raise OSError('private')
        with patch.object(compare.base,'run',side_effect=fake):
            with self.assertRaises(OSError): compare.run('lld-link',helper,(),None,None,BOUND,None,None,None,None,None,None,None)
        self.assertIs(helper.build,original)
    def test_selected_input_digests_are_bound_and_closed(self):
        class Bound:
            def __init__(self): self.items=[SimpleNamespace(digest=('%x' % n)*64) for n in range(1,7)]
        scoped=SimpleNamespace(BoundEnvironment=Bound,construct=object(),selection=object())
        helper=SimpleNamespace(build=lambda:None)
        args=('/s','/t','/b','/cargo','7'*64,'/home','/scratch')
        def fake(*values):
            values[4].BoundEnvironment()
            row=compare.base.unavailable();row.update(selectedInputs='held-and-rechecked',prerequisiteStage='complete')
            return row
        with patch.object(compare.base,'run',side_effect=fake):
            result=compare.run('lld-link',helper,args,'3'*64,None,scoped,None,None,None,None,None,None,None)
        self.assertEqual(result['toolDigests']['rustc'],'3'*64)
        self.assertEqual(result['toolDigests']['cargo'],'7'*64)
        self.assertTrue(compare.valid(result,'lld-link'))
        result['toolDigests']['compiler']='private';self.assertFalse(compare.valid(result,'lld-link'))
    def test_closed_case_binding(self):
        self.assertTrue(compare.valid(compare.unavailable('default'),'default'))
        self.assertFalse(compare.valid(compare.unavailable('default'),'lld-link'))
        with self.assertRaises(ValueError): compare.run('foreign',None,(),None,None,None,None,None,None,None,None,None,None)
if __name__=='__main__': unittest.main()
