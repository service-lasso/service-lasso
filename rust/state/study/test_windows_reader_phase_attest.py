import json
import unittest
import windows_reader_phase_attest as attest
from windows_reader_phase_control import SCHEMA, PHASES, OPEN

class PhaseAttest(unittest.TestCase):
    def test_only_complete_generic_receipt_and_fixed_source(self):
        raw=json.dumps(dict(schema=SCHEMA,qualified=False,sourceBinding='unverified',outcome='matched',fixture='retained',
            phases=[dict(phase=p,outcome='opened' if p in OPEN else 'refused',snapshot='matched') for p in PHASES])).encode()
        value=attest.attest(raw,attest.READERS[0],'a'*64,'b'*64,'win-arm64')
        self.assertEqual(value['sourceBinding'],'external-build-workflow');self.assertTrue(value['readerInspection'])
        for source,current,prior,host in (('foreign','a'*64,'b'*64,'win-arm64'),(attest.READERS[0],'x','b'*64,'win-arm64'),(attest.READERS[0],'a'*64,'b'*64,'win-amd64')):
            with self.assertRaises(ValueError): attest.attest(raw,source,current,prior,host)
        with self.assertRaises(ValueError): attest.attest(b'{}',attest.READERS[0],'a'*64,'b'*64,'win-arm64')

if __name__=='__main__': unittest.main()
