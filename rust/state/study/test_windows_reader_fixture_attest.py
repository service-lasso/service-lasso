"""External workflow attestation refuses malformed, partial and unknown inputs."""
import json
import unittest
from windows_reader_fixture_attest import CURRENT, READERS, attest

class Attestation(unittest.TestCase):
    def test_only_closed_generic_success_and_fixed_domains(self):
        raw=json.dumps({'schema':'service-lasso.reader-fixture-comparison.v1','qualified':False,
                        'sourceBinding':'unverified','outcome':'matched','fixture':'retained',
                        'readerInspection':False}).encode()
        self.assertEqual(attest(raw,READERS[0],'a'*64,'b'*64,'win-arm64')['currentSource'],CURRENT)
        for data,source,a,b,host in ((b'{}',READERS[0],'a'*64,'b'*64,'win-arm64'),
             (raw,'wrong','a'*64,'b'*64,'win-arm64'),(raw,READERS[0],'x'*64,'b'*64,'win-arm64'),
             (raw,READERS[0],'a'*64,'b'*64,'linux'),(raw,READERS[0],'a'*64,'B'*64,'win-arm64')):
            with self.assertRaises(ValueError):attest(data,source,a,b,host)

if __name__=='__main__':unittest.main()
