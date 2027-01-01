"""Only an exact generated image control may be reported as observed."""
import json
import unittest
from windows_reader_image_control import EXPECTED_SCHEMA, receipt

class Receipt(unittest.TestCase):
    def test_requires_exact_success(self):
        row={'schema':EXPECTED_SCHEMA,'qualified':False,'heldAndBound':True,'negativeControls':6}
        raw=json.dumps(row).encode()
        self.assertEqual(receipt(0,raw)['outcome'],'observed')
        for code, data in ((1,raw),(None,b''),(0,b'private path'),(0,b'{}'),(0,b'x'*4097),
                           (0,b'{"qualified":false,"qualified":false}'),
                           (0,json.dumps(dict(row,qualified=0)).encode()),
                           (0,json.dumps(dict(row,heldAndBound=1)).encode()),
                           (0,json.dumps(dict(row,negativeControls=True)).encode())):
            result=receipt(code,data)
            self.assertEqual((result['outcome'],result['processTreeExit'],result['fixture']),
                             ('unavailable','unverified','runner-teardown'))
            self.assertNotIn('private path',str(result))

if __name__ == '__main__': unittest.main()
