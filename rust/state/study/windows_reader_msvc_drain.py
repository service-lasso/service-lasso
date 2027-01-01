"""Closed observation of the existing owned Job drain; no extra wait or query."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import time
import windows_reader_msvc_stage as stage

BUDGET = {'positive', 'expired', 'unavailable'}
WAIT = {'returned', 'raised', 'not-entered', 'unavailable'}

class Observation:
    def __init__(self, clock=time.monotonic):
        self.clock=clock; self.entry='unavailable'; self.wait='not-entered'; self.called=False; self.capture='not-entered'
    def wrap_capture(self, original):
        def observed(capture, *args, **kwargs):
            first=self.capture=='not-entered'
            try: value=original(capture, *args, **kwargs)
            except BaseException:
                if first: self.capture='raised'
                raise
            if first: self.capture='returned'
            return value
        return observed
    def wrap(self, original):
        def observed(job, handles, deadline):
            # The first call is the normal gate; cleanup can make later calls.
            if self.called:
                return original(job, handles, deadline)
            self.called=True
            try: self.entry='positive' if self.clock() < deadline else 'expired'
            except BaseException: self.entry='unavailable'
            try:
                value=original(job, handles, deadline)
            except BaseException:
                self.wait='raised'
                raise
            self.wait='returned'
            return value
        return observed

def run(helper, arguments, rust_digest, cargo_factory, bound_module, discover, directories, image, data, job_class, observer):
    original=job_class.wait_empty_until
    job_class.wait_empty_until=observer.wrap(original)
    capture_class=stage.control.cargo_observation.Capture
    original_capture=capture_class.finish
    capture_class.finish=observer.wrap_capture(original_capture)
    try:
        value=stage.run(helper, arguments, rust_digest, cargo_factory, bound_module, discover, directories, image, data, stage.Observer())
    finally:
        job_class.wait_empty_until=original
        capture_class.finish=original_capture
    # Only a zero Cargo wait makes the first drain attributable to the main path.
    attributable=value['waitResult']=='zero' and observer.called
    value['schema']='service-lasso.reader-msvc-drain.v1'
    value['entryBudget']=observer.entry if attributable else 'unavailable'
    value['drainWait']=observer.wait if attributable else 'unavailable'
    value['captureFinish']=observer.capture if observer.capture in WAIT else 'unavailable'
    return value

def unavailable():
    value=stage.unavailable(); value['schema']='service-lasso.reader-msvc-drain.v1'
    value['entryBudget']='unavailable'; value['drainWait']='unavailable'; value['captureFinish']='unavailable'
    return value

def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()): return False
    if value['schema']!='service-lasso.reader-msvc-drain.v1' or value['entryBudget'] not in BUDGET or value['drainWait'] not in WAIT or value['captureFinish'] not in WAIT: return False
    old={key:item for key,item in value.items() if key not in ('entryBudget','drainWait','captureFinish')}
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
        from windows_reader_msvc_held import HeldDataFile, HeldDirectories, HeldNativeImage
        result=run(helper,tuple(getattr(args,name.replace('-','_')) for name in names),args.rust_digest,
                   HeldImage,bound,discover,HeldDirectories,HeldNativeImage,HeldDataFile,helper.OwnedJob,Observation())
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
