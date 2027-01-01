"""Closed observation of the existing owned Job drain; no extra wait or query."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import time
import windows_reader_msvc_stage as stage

import windows_reader_msvc_drain as base

BUDGET = {'positive', 'expired', 'unavailable'}
WAIT = {'returned', 'raised', 'not-entered', 'unavailable'}

class Observation(base.Observation):
    def __init__(self, clock=time.monotonic):
        super().__init__(clock); self.inside=False
        self.active='unavailable'; self.held='unavailable'; self.deadline='unavailable'; self.cleanup='not-entered'
    def wrap(self, original):
        observed=super().wrap(original)
        def call(job, handles, deadline):
            first=not self.called
            if first: self.inside=True
            try: return observed(job,handles,deadline)
            finally:
                if first:
                    self.inside=False
                    try: self.deadline='positive' if self.clock() < deadline else 'expired'
                    except BaseException: self.deadline='unavailable'
        return call
    def wrap_active(self, original):
        def call(job):
            try: value=original(job)
            except BaseException:
                if self.inside: self.active='raised'
                raise
            if self.inside: self.active='zero' if type(value) is int and value==0 else 'nonzero' if type(value) is int and value>0 else 'unavailable'
            return value
        return call
    def wrap_held(self, original):
        def call(handle, *args, **kwargs):
            try: value=original(handle,*args,**kwargs)
            except BaseException:
                if self.inside: self.held='raised'
                raise
            if self.inside: self.held='exited' if value is True else 'live' if value is False else 'unavailable'
            return value
        return call
    def wrap_cleanup(self, original):
        def call(*args,**kwargs):
            first=self.cleanup=='not-entered'
            try: value=original(*args,**kwargs)
            except BaseException:
                if first: self.cleanup='raised'
                raise
            if first: self.cleanup='returned'
            return value
        return call

def run(helper, arguments, rust_digest, cargo_factory, bound_module, discover, directories, image, data, job_class, held_class, observer):
    original=job_class.wait_empty_until
    original_active=job_class.active; original_held=held_class.exited; original_cleanup=helper.settle
    job_class.active=observer.wrap_active(original_active); held_class.exited=observer.wrap_held(original_held); helper.settle=observer.wrap_cleanup(original_cleanup)
    job_class.wait_empty_until=observer.wrap(original)
    capture_class=stage.control.cargo_observation.Capture
    original_capture=capture_class.finish
    capture_class.finish=observer.wrap_capture(original_capture)
    try:
        value=stage.run(helper, arguments, rust_digest, cargo_factory, bound_module, discover, directories, image, data, stage.Observer())
    finally:
        job_class.wait_empty_until=original
        capture_class.finish=original_capture
        job_class.active=original_active; held_class.exited=original_held; helper.settle=original_cleanup
    # Only a zero Cargo wait makes the first drain attributable to the main path.
    attributable=value['waitResult']=='zero' and observer.called
    value['schema']='service-lasso.reader-msvc-job-detail.v1'
    value['entryBudget']=observer.entry if attributable else 'unavailable'
    value['drainWait']=observer.wait if attributable else 'unavailable'
    value['captureFinish']=observer.capture if observer.capture in WAIT else 'unavailable'
    value.update(activeLast=observer.active if attributable else 'unavailable', heldLast=observer.held if attributable else 'unavailable', deadlineAfter=observer.deadline if attributable else 'unavailable', cleanupCall=observer.cleanup)
    return value

def unavailable():
    value=stage.unavailable(); value['schema']='service-lasso.reader-msvc-job-detail.v1'
    value['entryBudget']='unavailable'; value['drainWait']='unavailable'; value['captureFinish']='unavailable'
    value.update(activeLast='unavailable',heldLast='unavailable',deadlineAfter='unavailable',cleanupCall='unavailable')
    return value

def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()): return False
    if value['schema']!='service-lasso.reader-msvc-job-detail.v1' or value['entryBudget'] not in BUDGET or value['drainWait'] not in WAIT or value['captureFinish'] not in WAIT: return False
    if value['activeLast'] not in {'zero','nonzero','raised','unavailable'} or value['heldLast'] not in {'exited','live','raised','unavailable'} or value['deadlineAfter'] not in BUDGET or value['cleanupCall'] not in WAIT: return False
    old={key:item for key,item in value.items() if key not in ('entryBudget','drainWait','captureFinish','activeLast','heldLast','deadlineAfter','cleanupCall')}
    old['schema']='service-lasso.reader-msvc-stage.v1'
    return (stage.valid(old) and
            (value['waitResult']=='zero' or (value['entryBudget']=='unavailable' and value['drainWait']=='unavailable')) and
            (value['drainWait']!='unavailable' or value['entryBudget']=='unavailable'))

def main():
    parser=argparse.ArgumentParser(); names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--rust-digest',required=True); parser.add_argument('--child',action='store_true'); args=parser.parse_args()
    if args.child:
        import windows_reader_fixture_build_msvc as helper
        import windows_reader_msvc_bound as bound
        from windows_reader_image import HeldImage
        from windows_reader_msvc_discovery import discover
        from windows_reader_handles import Held
        from windows_reader_msvc_held import HeldDataFile, HeldDirectories, HeldNativeImage
        result=run(helper,tuple(getattr(args,name.replace('-','_')) for name in names),args.rust_digest,
                   HeldImage,bound,discover,HeldDirectories,HeldNativeImage,HeldDataFile,helper.OwnedJob,Held,Observation())
        print(json.dumps(result,sort_keys=True))
        return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    command.extend(['--rust-digest',args.rust_digest]); result=None
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        if len(child.stdout)<=4096: result=json.loads(child.stdout,object_pairs_hook=stage.control.cargo_observation.unique)
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='built' and result['cleanup']=='observed'): result=None
    except (OSError,ValueError,subprocess.SubprocessError): pass
    if result is None: result=unavailable()
    print(json.dumps(result,sort_keys=True))
    return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1

if __name__=='__main__': raise SystemExit(main())
