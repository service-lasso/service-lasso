import unittest
import windows_reader_phase_policy as policy

class Policy(unittest.TestCase):
    def test_closed_responses(self):
        for phase in policy.OPEN:
            self.assertEqual(policy.response(phase, 0, b'["Missing","Missing","Missing","Missing","Missing"]\r\n', b''), 'opened')
            for code, stdout, stderr in ((1,b'',b'unsupported schema\n'),(0,b'[]\n',b''),(0,b'["Missing"]',b''),(0,b'\xff',b''),(0,policy.OPEN_OUTPUT,b''),(0,b' '+policy.OPEN_OUTPUT+b'\n',b'')):
                with self.assertRaises(ValueError): policy.response(phase,code,stdout,stderr)
        for phase in set(policy.PHASES)-policy.OPEN:
            for error in policy.ERRORS: self.assertEqual(policy.response(phase,1,b'',error+b'\r\n'),'refused')
            for code, stdout, stderr in ((1,b'',b'access denied'),(2,b'',b'unsupported schema'),(1,b'output',b'unsupported schema'),(0,b'',b'unsupported schema'),(1,b'',b' unsupported schema\n'),(1,b'',b'unsupported schema\n\n'),(1,b'',b'unsupported schema \n')):
                with self.assertRaises(ValueError): policy.response(phase,code,stdout,stderr)

    def test_only_candidate_and_parent_write_time_may_change(self):
        row=('directory',(1,0,2,16,1,0,0,4,5),'s',None)
        file=('file',(1,0,3,0,1,0,2,4,5),'s','d')
        before={'.':row,policy.PARENT:row,policy.CANDIDATE:file}
        after={'.':row,policy.PARENT:('directory',(1,0,2,16,1,0,0,8,9),'s',None)}
        for phase in policy.REMOVE: policy.snapshots(phase,before,after)
        for change in ('file','identity','security'):
            altered=dict(after)
            if change=='file': altered['extra']=file
            if change=='identity': altered[policy.PARENT]=('directory',(1,0,99,16,1,0,0,8,9),'s',None)
            if change=='security': altered[policy.PARENT]=('directory',(1,0,2,16,1,0,0,8,9),'changed',None)
            with self.assertRaises(ValueError): policy.snapshots('candidate',before,altered)
        with self.assertRaises(ValueError): policy.snapshots('ordinary',before,after)
        policy.snapshots('ordinary',before,before)

if __name__=='__main__': unittest.main()
