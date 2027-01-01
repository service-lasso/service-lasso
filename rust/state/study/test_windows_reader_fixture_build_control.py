"""Build receipt never upgrades incomplete or caller-supplied source claims."""
import json
import unittest
from windows_reader_fixture_build_control import receipt

class Receipt(unittest.TestCase):
    def test_only_exact_bounded_unverified_build_is_accepted(self):
        row={'schema':'service-lasso.reader-fixture-build.v1','qualified':False,'sourceBinding':'unverified',
             'outcome':'built','processTreeExit':'verified','imageSha256':'a'*64}
        raw=json.dumps(row).encode();self.assertEqual(receipt(0,raw),row)
        for code,data in ((1,raw),(None,b''),(0,b'private path'),(0,b'{}'),
                          (0,json.dumps(dict(row,qualified=0)).encode()),
                          (0,json.dumps(dict(row,imageSha256='B'*64)).encode()),
                          (0,json.dumps(dict(row,source='invented')).encode()),
                          (0,b'{"qualified":false,"qualified":false}'),(0,b'x'*4097)):
            result=receipt(code,data)
            self.assertEqual((result['outcome'],result['sourceBinding'],result['processTreeExit']),
                             ('unavailable','unverified','unverified'))
            self.assertNotIn('private path',str(result))

if __name__=='__main__':unittest.main()
