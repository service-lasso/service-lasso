"""The generic create-only receipt never manufactures provenance or success."""
import json
import unittest
from windows_reader_fixture_control import receipt

class Receipt(unittest.TestCase):
    def test_only_exact_unverified_match_is_accepted(self):
        row={'schema':'service-lasso.reader-fixture-comparison.v1','qualified':False,
             'sourceBinding':'unverified','outcome':'matched','fixture':'retained','readerInspection':False}
        raw=json.dumps(row).encode()
        self.assertEqual(receipt(0,raw),row)
        for code,data in ((1,raw),(None,b''),(0,b'private path'),(0,b'{}'),
                          (0,json.dumps(dict(row,qualified=0)).encode()),
                          (0,json.dumps(dict(row,readerInspection=0)).encode()),
                          (0,json.dumps(dict(row,currentSource='invented')).encode()),
                          (0,b'{"qualified":false,"qualified":false}'),(0,b'x'*4097)):
            output=receipt(code,data)
            self.assertEqual(output['outcome'],'unavailable')
            self.assertEqual(output['sourceBinding'],'unverified')
            self.assertNotIn('private path',str(output))

if __name__=='__main__':unittest.main()
