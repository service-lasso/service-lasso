"""Generated-only self-membership and existing cleanup call observations."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_msvc_job_detail as base
import windows_reader_msvc_stage as stage

CALLS={'returned','raised','not-entered','unavailable'}
MEMBERS={'inside','outside','unavailable'}
ACTIVE={'zero','nonzero','raised','unavailable'}

class Observation:
    def __init__(self):
        self.membership='unavailable';self.inside=False;self.active='unavailable'
        self.abort='not-entered';self.close='not-entered';self.image='not-entered'
    def membership_probe(self, job, probe):
        try:
            result=probe(job)
            self.membership='inside' if result is True else 'outside' if result is False else 'unavailable'
        except BaseException: self.membership='unavailable'
        return Sentinel()
    def scope(self, original):
        def call(*args,**kwargs):
            self.inside=True
            try: return original(*args,**kwargs)
            finally: self.inside=False
        return call
    def call(self, name, original):
        def wrapped(*args,**kwargs):
            observe=self.inside if name in ('abort','close') else True
            try: result=original(*args,**kwargs)
            except BaseException:
                if observe: setattr(self,name,'raised')
                raise
            if observe: setattr(self,name,'returned')
            return result
        return wrapped
    def active_call(self, original):
        def call(*args,**kwargs):
            try: result=original(*args,**kwargs)
            except BaseException:
                if self.inside: self.active='raised'
                raise
            if self.inside: self.active='zero' if type(result) is int and result==0 else 'nonzero' if type(result) is int and result>0 else 'unavailable'
            return result
        return call
class Sentinel:
    def close(self): pass

def run(helper, args, digest, cargo_factory, bound, discover, directories, image, data, job_class, held_class, probe, observation):
    old_job=helper.OwnedJob;old_settle=helper.settle;old_image=helper.HeldImage
    old_active=job_class.active;old_abort=job_class.abort;old_close=job_class.close
    def factory(*a,**kw):
        if 'before_spawn' in kw: return old_job(*a,**kw)
        kw['before_spawn']=lambda job: observation.membership_probe(job,probe)
        return old_job(*a,**kw)
    class ObservedImage(old_image):
        def close(self): return observation.call('image',super().close)()
    helper.OwnedJob=factory;helper.settle=observation.scope(old_settle);helper.HeldImage=ObservedImage
    job_class.active=observation.active_call(old_active)
    job_class.abort=observation.call('abort',old_abort);job_class.close=observation.call('close',old_close)
    try:
        result=base.run(helper,args,digest,cargo_factory,bound,discover,directories,image,data,job_class,held_class,base.Observation())
    finally:
        helper.OwnedJob=old_job;helper.settle=old_settle;helper.HeldImage=old_image
        job_class.active=old_active;job_class.abort=old_abort;job_class.close=old_close
    result['schema']='service-lasso.reader-msvc-cleanup-detail.v1'
    result.update(controllerMembership=observation.membership,cleanupActiveLast=observation.active,
                  cleanupAbort=observation.abort,cleanupClose=observation.close,imageClose=observation.image)
    return result

def unavailable():
    result=base.unavailable();result['schema']='service-lasso.reader-msvc-cleanup-detail.v1'
    result.update(controllerMembership='unavailable',cleanupActiveLast='unavailable',cleanupAbort='unavailable',cleanupClose='unavailable',imageClose='unavailable')
    return result

def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()) or value['schema']!='service-lasso.reader-msvc-cleanup-detail.v1': return False
    if value['controllerMembership'] not in MEMBERS or value['cleanupActiveLast'] not in ACTIVE: return False
    if any(value[key] not in CALLS for key in ('cleanupAbort','cleanupClose','imageClose')): return False
    old={k:v for k,v in value.items() if k not in ('controllerMembership','cleanupActiveLast','cleanupAbort','cleanupClose','imageClose')}
    old['schema']='service-lasso.reader-msvc-job-detail.v1'
    return base.valid(old)

def main():
    parser=argparse.ArgumentParser();names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--rust-digest',required=True);parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        import ctypes
        import windows_reader_fixture_build_msvc as helper
        import windows_reader_msvc_bound as bound
        import windows_reader_job as job
        from windows_reader_handles import Held
        from windows_reader_image import HeldImage
        from windows_reader_msvc_discovery import discover
        from windows_reader_msvc_held import HeldDataFile,HeldDirectories,HeldNativeImage
        kernel=ctypes.WinDLL('kernel32',use_last_error=True);current=kernel.GetCurrentProcess
        current.argtypes=[];current.restype=job.HANDLE
        def probe(owned):
            member=job.wintypes.BOOL()
            if not job.in_job(current(),owned.handle,ctypes.byref(member)): return None
            return bool(member.value)
        result=run(helper,tuple(getattr(args,n.replace('-','_')) for n in names),args.rust_digest,HeldImage,bound,discover,HeldDirectories,HeldNativeImage,HeldDataFile,helper.OwnedJob,Held,probe,Observation())
        print(json.dumps(result,sort_keys=True))
        return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    command.extend(['--rust-digest',args.rust_digest]);result=None
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        if len(child.stdout)<=4096: result=json.loads(child.stdout,object_pairs_hook=stage.control.cargo_observation.unique)
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='built' and result['cleanup']=='observed'): result=None
    except (OSError,ValueError,subprocess.SubprocessError): pass
    if result is None: result=unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
if __name__=='__main__': raise SystemExit(main())
