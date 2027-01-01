"""Fixed failure attribution while delegating the generated phase runner."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_phase_run as runner
import windows_reader_phase_control as control
import windows_reader_msvc_stage as stage

SCHEMA='service-lasso.reader-windows-phase-detail.v1'
STAGES=('setup','result','image-open','image-verify','image-close','chain-open','chain-enter','chain-verify','chain-close',
        'create','seed','shape','snapshot-before','snapshot-after','inspect','response','compare')

class Observer:
    def __init__(self): self.phase='unavailable';self.failed_phase='unavailable';self.failed_stage='unavailable'
    def select(self,root):
        try:
            name=Path(root).name
            self.phase=name if name in runner.PHASES else 'unavailable'
        except BaseException: self.phase='unavailable'
    def call(self,name,fn,*args,**kwargs):
        try: return fn(*args,**kwargs)
        except BaseException:
            try:
                if self.failed_stage=='unavailable':
                    self.failed_stage=name if name in STAGES else 'unavailable';self.failed_phase=self.phase
            except BaseException: pass
            raise

class Image:
    def __init__(self,held,observer): self.held,self.observer=held,observer;self.path=held.path
    def bind_process(self,*a,**kw): return self.held.bind_process(*a,**kw)
    def verify(self): return self.observer.call('image-verify',self.held.verify)
    def close(self): return self.observer.call('image-close',self.held.close)

class Chain:
    def __init__(self,held,observer): self.held,self.observer=held,observer
    def __enter__(self): self.observer.call('chain-enter',self.held.__enter__);return self
    def __exit__(self,*args): return self.observer.call('chain-close',self.held.__exit__,*args)
    def verify(self): return self.observer.call('chain-verify',self.held.verify)


def observe(args, *, image_factory, chain_factory, snapshotter, creator, job_factory, remaining, settle):
    observer=Observer();counts={}
    old_seed,old_shape,old_inspect=runner.seed,runner.shape,runner.inspect
    old_response,old_snapshots=runner.policy.response,runner.policy.snapshots
    def image(*a): return Image(observer.call('image-open',image_factory,*a),observer)
    def chain(*a): return Chain(observer.call('chain-open',chain_factory,*a),observer)
    def create(image,root,environment): observer.select(root);return observer.call('create',creator,image,root,environment)
    def snapshot(root):
        phase=observer.phase;count=counts.get(phase,0);counts[phase]=count+1
        return observer.call('snapshot-before' if count==0 else 'snapshot-after',snapshotter,root)
    def seed(root): return observer.call('seed',old_seed,root)
    def shape(root,phase): return observer.call('shape',old_shape,root,phase)
    def inspect(*a,**kw): return observer.call('inspect',old_inspect,*a,**kw)
    def response(*a,**kw): return observer.call('response',old_response,*a,**kw)
    def snapshots(*a,**kw): return observer.call('compare',old_snapshots,*a,**kw)
    runner.seed=seed;runner.shape=shape;runner.inspect=inspect
    runner.policy.response=response;runner.policy.snapshots=snapshots
    try:
        try:
            value=runner.run(*args,image_factory=image,chain_factory=chain,snapshotter=snapshot,creator=create,
                             job_factory=job_factory,remaining=remaining,settle=settle)
            def accept():
                if control.receipt(0,json.dumps(value).encode())['outcome']!='matched': raise ValueError('result unavailable')
            observer.call('result',accept)
            outcome='matched'
        except BaseException:
            if observer.failed_stage=='unavailable': observer.failed_stage='setup'
            outcome='unavailable'
    finally:
        runner.seed=old_seed;runner.shape=old_shape;runner.inspect=old_inspect
        runner.policy.response=old_response;runner.policy.snapshots=old_snapshots
    return {'schema':SCHEMA,'qualified':False,'outcome':outcome,
            'failurePhase':observer.failed_phase,'failureStage':observer.failed_stage,
            'cleanup':'unverified' if outcome=='unavailable' else 'observed'}


def unavailable():
    return {'schema':SCHEMA,'qualified':False,'outcome':'unavailable',
            'failurePhase':'unavailable','failureStage':'unavailable','cleanup':'unverified'}


def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()) or value.get('schema')!=SCHEMA or value.get('qualified') is not False: return False
    if value['outcome'] not in ('matched','unavailable') or value['failurePhase'] not in (*runner.PHASES,'unavailable') or value['failureStage'] not in (*STAGES,'unavailable'): return False
    if value['outcome']=='matched': return value['failurePhase']=='unavailable' and value['failureStage']=='unavailable' and value['cleanup']=='observed'
    return value['cleanup']=='unverified'


def main():
    parser=argparse.ArgumentParser();names=('scratch','current','current-digest','prior','prior-digest','source')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        try:
            from windows_reader_image import HeldImage
            from windows_snapshot import HeldChain,snapshot
            from windows_reader_fixture_run import created
            from windows_reader_job import OwnedJob,remaining
            from windows_reader_cleanup import settle
            values=tuple(getattr(args,name.replace('-','_')) for name in names)
            result=observe(values,image_factory=HeldImage,chain_factory=HeldChain,snapshotter=snapshot,creator=created,
                           job_factory=OwnedJob,remaining=remaining,settle=settle)
        except BaseException: result=unavailable()
        print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        result=json.loads(child.stdout,object_pairs_hook=stage.control.cargo_observation.unique) if len(child.stdout)<=4096 else None
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='matched'): result=None
    except (OSError,ValueError,subprocess.SubprocessError):result=None
    if result is None:result=unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1

if __name__=='__main__':raise SystemExit(main())
