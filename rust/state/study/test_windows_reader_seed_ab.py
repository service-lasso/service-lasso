import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_seed_ab as probe
import windows_reader_seed_ab_control as control
import windows_reader_seed_delta as delta
from test_windows_reader_phase_run import Image,Chain,remaining,clean
from windows_reader_unseeded import OWNER

class SeedAB(unittest.TestCase):
    def test_same_root_and_exact_delta(self):
        directory=('directory',(1,0,2,16,1,0,0,4,5),'a'*64,None)
        file=('file',(1,0,3,0,1,0,len(delta.RAW),4,5),'a'*64,delta.DIGEST)
        before={'.':directory,delta.PARENT:directory}
        seeded={'.':directory,delta.PARENT:('directory',(1,0,2,16,1,0,0,8,9),'a'*64,None),**{name:file for name in delta.FILES}}
        with tempfile.TemporaryDirectory() as temp:
            args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,probe.READERS[0]);roots=[]
            def snapshot(root): roots.append(root);return [before,before,seeded,seeded][len(roots)-1]
            responses=[(0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b''),(1,b'',OWNER+b'\n')]
            with patch.object(probe,'inspect',side_effect=responses),patch.object(probe,'seed'):
                value=probe.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=snapshot,
                    creator=lambda _i,r,_e:r.mkdir(),job_factory=None,remaining=remaining,settle=clean)
            self.assertEqual((value['initial'],value['seeded']),('opened','owner'))
            self.assertEqual(len(set(roots)),1);self.assertEqual(value['seedDelta'],'matched')
            self.assertEqual(control.receipt(0,json.dumps(value).encode()),value)
            bad=dict(value,seedDelta='changed');self.assertEqual(control.receipt(0,json.dumps(bad).encode()),control.unavailable())

    def test_bad_seed_or_failed_inspect_stops(self):
        directory=('directory',(1,0,2,16,1,0,0,4,5),'a'*64,None);before={'.':directory,delta.PARENT:directory}
        for mode in ('seed','inspect','mutation'):
            with self.subTest(mode=mode),tempfile.TemporaryDirectory() as temp:
                args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,probe.READERS[0]);calls=[]
                def snapshot(root):
                    calls.append(root)
                    return {'.':directory} if mode=='mutation' and len(calls)==2 else before
                def inspect(*_):
                    if mode=='inspect':raise ValueError('private')
                    return (0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b'')
                with patch.object(probe,'inspect',side_effect=inspect),patch.object(probe,'seed'):
                    with self.assertRaises(ValueError):probe.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=snapshot,
                        creator=lambda _i,r,_e:r.mkdir(),job_factory=None,remaining=remaining,settle=clean)
                self.assertLessEqual(len(calls),3)

if __name__=='__main__':unittest.main()
