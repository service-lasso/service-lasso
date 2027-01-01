import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_unseeded as probe
import windows_reader_unseeded_control as control
from test_windows_reader_phase_run import Image,Chain,remaining,clean

class Unseeded(unittest.TestCase):
    def test_exact_response_classes(self):
        opened=b'["Missing","Missing","Missing","Missing","Missing"]\n'
        self.assertEqual(probe.classify(0,opened,b''),'opened')
        self.assertEqual(probe.classify(1,b'',probe.OWNER+b'\r\n'),'owner')
        for values in ((1,b'',probe.OWNER),(1,b'',probe.OWNER+b'\n\n'),(1,b'',b'private\n'),(2,b'',probe.OWNER+b'\n')):
            with self.assertRaises(ValueError):probe.classify(*values)

    def test_two_fresh_roots_and_failures(self):
        with tempfile.TemporaryDirectory() as temp:
            args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,probe.READERS[0])
            created=[];snapshots=[]
            def creator(image,root,_env):created.append((image.path.name,root.name));root.mkdir()
            def snapshot(root):snapshots.append(root.name);return {'.':'fixed'}
            responses=[(0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b''),(1,b'',probe.OWNER+b'\n')]
            with patch.object(probe,'inspect',side_effect=responses):
                value=probe.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=snapshot,creator=creator,job_factory=None,remaining=remaining,settle=clean)
            self.assertEqual(created,[('current.exe','current-created'),('prior.exe','prior-created')])
            self.assertEqual([row['response'] for row in value['roots']],['opened','owner'])
            self.assertEqual(snapshots,['current-created','current-created','prior-created','prior-created'])
            self.assertNotIn('source',value);self.assertEqual(value['sourceBinding'],'unverified')
            self.assertEqual(control.receipt(0,json.dumps(value).encode()),value)
            bad=dict(value,roots=value['roots'][:1]);self.assertEqual(control.receipt(0,json.dumps(bad).encode()),control.unavailable())
        with tempfile.TemporaryDirectory() as temp:
            args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,probe.READERS[0]);calls=[]
            def creator(image,root,_env):calls.append(root.name);root.mkdir()
            with patch.object(probe,'inspect',return_value=(1,b'',b'private\n')):
                with self.assertRaises(ValueError):probe.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=lambda _:{'.':'fixed'},creator=creator,job_factory=None,remaining=remaining,settle=clean)
            self.assertEqual(calls,['current-created'])

    def test_mutation_and_cleanup_errors_never_succeed(self):
        for mode in ('mutation','inspect-error','close-error'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,probe.READERS[0]);calls=[]
                class FailingImage(Image):
                    def close(self):
                        super().close()
                        if mode=='close-error':raise ValueError('private')
                def snapshot(root):
                    calls.append(root.name)
                    return {'.': 'changed' if mode=='mutation' and len(calls)==2 else 'fixed'}
                def inspected(*_):
                    if mode=='inspect-error':raise ValueError('private')
                    return (0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b'')
                with patch.object(probe,'inspect',side_effect=inspected):
                    with self.assertRaises(ValueError):probe.run(*args,image_factory=FailingImage,chain_factory=Chain,snapshotter=snapshot,creator=lambda _i,r,_e:r.mkdir(),job_factory=None,remaining=remaining,settle=clean)

if __name__=='__main__':unittest.main()
