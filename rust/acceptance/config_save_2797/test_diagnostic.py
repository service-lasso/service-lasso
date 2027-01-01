import json, unittest
from run import closed

class Receipt(unittest.TestCase):
    def test_success_requires_complete_stages_and_identity(self):
        body = json.dumps(dict(schema='service-lasso.config-save-2797.v1',get='passed',putCount=1,status=200,final='updated',backup='original'),separators=(',',':')).encode()
        stages = b''.join(b'DIAG2797:'+name.encode()+b':passed:none\n' for name in ('request-entry','backup-directory','backup-content','backup-metadata','temporary-content','rename','audit-success','response'))
        self.assertFalse(closed(body,stages)['qualified'])
        for bad in (b'', stages+b'DIAG2797:rename:passed:none\n', stages+b'DIAG2797:unknown:passed:none\n', stages+b'DIAG2797:rename:failed:EACCES\n'):
            with self.assertRaises(ValueError): closed(body,bad)
    def test_failure_is_closed_and_never_reports_raw_error(self):
        body = b'{"schema":"service-lasso.config-save-2797.v1","get":"passed","putCount":1,"status":500,"final":"original","backup":"absent"}'
        result = closed(body,b'private raw error\nDIAG2797:request-entry:passed:none\nDIAG2797:backup-directory:failed:EACCES\n')
        self.assertEqual(result['stages']['backup-directory'],{'outcome':'failed','category':'EACCES'})
        self.assertNotIn('private',json.dumps(result))
        for bad in (b'', b'DIAG2797:request-entry:passed:none\nDIAG2797:backup-directory:failed:secret\n', b'DIAG2797:request-entry:passed:none\nDIAG2797:backup-directory:passed:EPERM\n', b'DIAG2797:request-entry:passed:none\nDIAG2797:rename:passed:none\n'):
            with self.assertRaises(ValueError): closed(body,bad)
    def test_boolean_count_and_impossible_order_rejected(self):
        body = b'{"schema":"service-lasso.config-save-2797.v1","get":"passed","putCount":true,"status":500,"final":"original","backup":"absent"}'
        with self.assertRaises(ValueError): closed(body,b'DIAG2797:request-entry:passed:none\n')

    def test_invalid_result_is_rejected(self):
        with self.assertRaises(ValueError): closed(b'{}',b'')
        with self.assertRaises(ValueError): closed(b'x'*262145,b'')

if __name__ == '__main__': unittest.main()
