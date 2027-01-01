"""Closed Job-control output cannot convert partial results into a pass."""
import json
import unittest
from windows_reader_job_control import EXPECTED, receipt

class Receipt(unittest.TestCase):
    def test_success_requires_exact_receipt_and_zero_exit(self):
        self.assertEqual(receipt(0, json.dumps(EXPECTED).encode())['outcome'], 'observed')
        for code, raw in ((1, json.dumps(EXPECTED).encode()), (None, b''), (0, b'private path'),
                          (0, b'{}'), (0, b'{"qualified":false,"qualified":false}'),
                          (0, json.dumps(dict(EXPECTED, qualified=0)).encode()),
                          (0, json.dumps(dict(EXPECTED, controllerDeathTreeExit=1)).encode()),
                          (0, b'x'*4097)):
            value = receipt(code, raw)
            self.assertEqual((value['outcome'], value['cleanup']), ('unavailable', 'unverified'))
            self.assertNotIn('private path', str(value))

if __name__ == '__main__': unittest.main()
