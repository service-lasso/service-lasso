import json
import unittest
from unittest.mock import patch
import windows_reader_response_detail as detail

class ResponseDetail(unittest.TestCase):
    def test_fixed_classes_and_no_raw_text(self):
        values=['Missing','Current','Legacy','Corrupt','Untrusted']
        result=detail.classify(0,json.dumps(values).encode(),b'')
        self.assertEqual(result['stdout'],'known-five');self.assertEqual(result['classifications'],values)
        for raw,label in detail.ERRORS.items():
            self.assertEqual(detail.classify(1,b'',raw+b'\r\n')['stderr'],label)
        self.assertEqual(detail.classify(1,b'',b'Windows ReadFile failed (12345)\n')['stderr'],'windows-api')
        self.assertEqual(detail.classify(1,b'',b'state IO: private path\n')['stderr'],'io')
        self.assertNotIn('private',str(detail.classify(1,b'',b'state IO: private path\n')))
        for stdout in (b'private',b'["Missing"]',b'["private","Missing","Missing","Missing","Missing"]'):
            self.assertEqual(detail.classify(0,stdout,b'')['stdout'],'other')
        self.assertEqual(detail.classify(0,b'x'*4097,b''),detail.unknown())
        self.assertEqual(detail.classify(None,b'',b''),detail.unknown())

    def test_observer_restores_and_binds_only_response_failure(self):
        original=detail.base.runner.policy.response
        def fake(*_a,**_k):
            try: detail.base.runner.policy.response('ordinary',0,b'["Missing","Missing","Missing","Missing","Untrusted"]\n',b'')
            except ValueError: pass
            result=detail.base.unavailable();result.update(failureStage='response',failurePhase='ordinary')
            return result
        with patch.object(detail.base,'observe',side_effect=fake):result=detail.observe(())
        self.assertIs(detail.base.runner.policy.response,original)
        self.assertTrue(detail.valid(result));self.assertEqual(result['response']['classifications'][-1],'Untrusted')
        result['failureStage']='inspect';self.assertFalse(detail.valid(result))
        with patch.object(detail.base,'observe',return_value=detail.base.unavailable()):
            result=detail.observe(())
        self.assertEqual(result['response'],detail.unknown())

if __name__=='__main__':unittest.main()
