import io
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch
import windows_reader_phase_run as runner
import windows_reader_phase_policy as policy

class Image:
    rows=[]
    def __init__(self,path,digest,machine): self.path=path;self.closed=False;Image.rows.append(self)
    def bind_process(self,*_): return None
    def verify(self):
        if self.closed: raise ValueError('closed')
    def close(self): self.closed=True

class Chain:
    rows=[]
    def __init__(self,path): self.path=path;self.closed=False;Chain.rows.append(self)
    def __enter__(self): return self
    def __exit__(self,*_): self.closed=True
    def verify(self):
        if self.closed: raise ValueError('closed')

class Job:
    def __init__(self,data=b'[]\n',error=b'',code=0,wait_error=False):
        def wait(**_):
            if wait_error: raise TimeoutError('private')
            return code
        self.process=SimpleNamespace(stdout=io.BytesIO(data),stderr=io.BytesIO(error),wait=wait)
        self.bound=SimpleNamespace(close=lambda:None);self.aborted=False
    def wait_empty_until(self,*_): pass
    def abort(self,*_): self.aborted=True

def remaining(_): return 5

def clean(job, handles, check=None):
    for h in handles: h.close()
    if check: check()

class PhaseRun(unittest.TestCase):
    def setUp(self): Image.rows=[];Chain.rows=[]
    def test_complete_capture_and_forced_cleanup_refused(self):
        image=Image(Path('/image'),None,None);job=Job(data=b'["Missing"]\n')
        self.assertEqual(runner.inspect(image,Path('/root'),{},lambda *a,**k:job,remaining,clean),(0,b'["Missing"]\n',b''))
        job=Job()
        def forced(job, handles, check=None): job.abort(handles);clean(job,handles,check)
        with self.assertRaises(ValueError): runner.inspect(image,Path('/root'),{},lambda *a,**k:job,remaining,forced)
        self.assertTrue(job.aborted)

    def test_wait_overflow_and_settlement_failures_refuse(self):
        image=Image(Path('/image'),None,None)
        for mode in ('wait','overflow','settle'):
            job=Job(data=b'x'*4097 if mode=='overflow' else b'[]\n',wait_error=mode=='wait')
            def settle(job,handles,check=None):
                clean(job,handles,check)
                if mode=='settle': raise ValueError('cleanup unavailable')
            with self.subTest(mode=mode), self.assertRaises(Exception):
                runner.inspect(image,Path('/root'),{},lambda *a,**k:job,remaining,settle)

    def test_capture_thread_start_failure_still_settles(self):
        image=Image(Path('/image'),None,None)
        for failure in (0,1):
            job=Job(); calls=[]; original=runner.Capture.start
            def partial(capture):
                if failure==0: raise RuntimeError('private')
                capture.threads[0].start();capture.started=1
                raise RuntimeError('private')
            def settled(job,handles,check=None): calls.append('settle');clean(job,handles,check)
            with self.subTest(failure=failure), patch.object(runner.Capture,'start',partial):
                with self.assertRaises(RuntimeError): runner.inspect(image,Path('/root'),{},lambda *a,**k:job,remaining,settled)
            self.assertEqual(calls,['settle'])

    def test_root_image_replacement_late_mutation_and_close_failure_refuse(self):
        directory=('directory',(1,0,2,16,1,0,0,4,5),'s',None)
        for mode in ('root','image','mutation','close'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                calls=[]
                class CheckedChain(Chain):
                    def __init__(self,path): super().__init__(path);self.checks=0
                    def verify(self):
                        super().verify();self.checks+=1
                        if mode=='root' and self.path.name=='ordinary' and self.checks==3: raise ValueError('root changed')
                class CheckedImage(Image):
                    def __init__(self,path,digest,machine): super().__init__(path,digest,machine);self.checks=0
                    def verify(self):
                        super().verify();self.checks+=1
                        if mode=='image' and self.path.name=='prior.exe' and self.checks==2: raise ValueError('image changed')
                    def close(self):
                        super().close()
                        if mode=='close' and self.path.name=='prior.exe': raise ValueError('close failed')
                def creator(_image,root,_env): root.mkdir()
                def snapshot(root):
                    calls.append(root.name)
                    if mode=='mutation' and len(calls)==2: return {'.':('directory',(1,0,99,16,1,0,0,4,5),'s',None)}
                    return {'.':directory}
                args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,runner.READERS[0])
                with patch.object(runner,'PHASES',('ordinary',)),patch.object(runner,'seed'),patch.object(runner,'shape'), \
                     patch.object(runner,'inspect',return_value=(0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b'')):
                    with self.assertRaises(ValueError): runner.run(*args,image_factory=CheckedImage,chain_factory=CheckedChain,
                        snapshotter=snapshot,creator=creator,job_factory=None,remaining=remaining,settle=clean)
                self.assertTrue(all(row.closed for row in Image.rows));self.assertTrue(all(row.closed for row in Chain.rows))
                Image.rows=[];Chain.rows=[]

    def test_nine_isolated_phases_and_response_failure_stops(self):
        directory=('directory',(1,0,2,16,1,0,0,4,5),'s',None)
        file=('file',(1,0,3,0,1,0,2,4,5),'s','d')
        def creator(_image,root,_env): root.mkdir()
        with tempfile.TemporaryDirectory() as temp:
            counts={}
            def snapshot(root):
                name=root.name;counts[name]=counts.get(name,0)+1
                rows={'.':directory,policy.PARENT:directory}
                if name in policy.REMOVE and counts[name]==1: rows[policy.CANDIDATE]=file
                return rows
            def inspect(_image,root,*_):
                return (0,b'["Missing","Missing","Missing","Missing","Missing"]\n',b'') if root.name in policy.OPEN else (1,b'',b'unsupported schema\n')
            args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,runner.READERS[0])
            with patch.object(runner,'seed'),patch.object(runner,'shape'),patch.object(runner,'inspect',side_effect=inspect):
                result=runner.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=snapshot,creator=creator,job_factory=None,remaining=remaining,settle=clean)
            self.assertEqual([row['phase'] for row in result['phases']],list(runner.PHASES))
            self.assertNotIn('source',result);self.assertEqual(result['sourceBinding'],'unverified')
            self.assertTrue(all(row.closed for row in Image.rows));self.assertTrue(all(row.closed for row in Chain.rows))
        with tempfile.TemporaryDirectory() as temp:
            calls=[]
            def snapshot(root): calls.append(root.name);return {'.':directory}
            args=(Path(temp),Path(temp)/'current.exe','a'*64,Path(temp)/'prior.exe','b'*64,runner.READERS[0])
            with patch.object(runner,'seed'),patch.object(runner,'shape'),patch.object(runner,'inspect',return_value=(1,b'',b'access denied')):
                with self.assertRaises(ValueError): runner.run(*args,image_factory=Image,chain_factory=Chain,snapshotter=snapshot,creator=creator,job_factory=None,remaining=remaining,settle=clean)
            self.assertEqual(calls,['ordinary'])

if __name__=='__main__': unittest.main()
