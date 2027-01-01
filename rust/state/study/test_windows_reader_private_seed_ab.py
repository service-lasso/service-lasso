import json
import unittest
from unittest.mock import patch
import windows_reader_private_seed_ab as control

class PrivateSeedAB(unittest.TestCase):
    def test_delegation_restoration_and_closed_receipt(self):
        original=control.base.seed;calls=[]
        def fake(*_args,**_kwargs):
            control.base.seed('/generated')
            return dict(schema=control.base.SCHEMA,qualified=False,sourceBinding='unverified',outcome='observed',fixture='retained',initial='opened',seeded='owner',seedDelta='matched',snapshots='matched')
        with patch.object(control.base,'run',side_effect=fake),patch.object(control.seed,'create',side_effect=lambda root,backend:calls.append((root,backend))):
            result=control.run((),object())
        self.assertIs(control.base.seed,original);self.assertEqual(len(calls),1)
        self.assertEqual(control.receipt(0,json.dumps(result).encode()),result)
        for bad in (dict(result,seeded='private'),dict(result,sourceBinding='external'),dict(result,extra='private')):
            self.assertEqual(control.receipt(0,json.dumps(bad).encode()),control.unavailable())
        self.assertEqual(control.receipt(1,json.dumps(result).encode()),control.unavailable())
    def test_exception_restores_seed(self):
        original=control.base.seed
        with patch.object(control.base,'run',side_effect=ValueError('private')):
            with self.assertRaises(ValueError):control.run((),object())
        self.assertIs(control.base.seed,original)

if __name__=='__main__':unittest.main()
