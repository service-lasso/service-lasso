"""Generated ARM build cases; requested linker flavor is not invocation proof."""
import argparse
import json
import re
from types import SimpleNamespace
from pathlib import Path
import subprocess
import sys
import windows_reader_msvc_cleanup_detail as base
import windows_reader_msvc_stage as stage

CASES={'default','lld-link'}
FLAG='-C linker-flavor=lld-link'
TOOLS=('compiler','linker','rustc','vcArchive','umArchive','ucrtArchive','cargo')

def run(case, helper, args, digest, cargo, bound, discover, directories, image, data, job, held, probe):
    if case not in CASES: raise ValueError('comparison unavailable')
    original=helper.build
    measured=None
    class ObservedBound(bound.BoundEnvironment):
        def __init__(self,*a,**kw):
            nonlocal measured
            super().__init__(*a,**kw)
            try:
                values=[item.digest for item in self.items]+[args[4]]
                if len(values)==len(TOOLS) and all(type(value) is str and re.fullmatch(r'[0-9a-f]{64}',value) for value in values) and values[2]==digest:
                    measured=dict(zip(TOOLS,values))
            except BaseException: measured=None
    scoped=SimpleNamespace(BoundEnvironment=ObservedBound,construct=bound.construct,selection=bound.selection)
    def build(*arguments,**kwargs):
        original_env=helper.msvc_environment
        def environment():
            values=dict(original_env())
            if 'RUSTFLAGS' in values or 'CARGO_ENCODED_RUSTFLAGS' in values: raise ValueError('comparison unavailable')
            if case=='lld-link': values['RUSTFLAGS']=FLAG
            return values
        helper.msvc_environment=environment
        try: return original(*arguments,**kwargs)
        finally: helper.msvc_environment=original_env
    helper.build=build
    try: result=base.run(helper,args,digest,cargo,scoped,discover,directories,image,data,job,held,probe,base.Observation())
    finally: helper.build=original
    result['schema']='service-lasso.reader-msvc-linker-compare.v1';result['requestedCase']=case
    result['toolDigests']=measured if result['selectedInputs']=='held-and-rechecked' else None
    return result

def unavailable(case):
    result=base.unavailable();result['schema']='service-lasso.reader-msvc-linker-compare.v1';result['requestedCase']=case;result['toolDigests']=None
    return result

def valid(value,case):
    if case not in CASES or type(value) is not dict or set(value)!=set(unavailable(case)) or value['schema']!='service-lasso.reader-msvc-linker-compare.v1' or value['requestedCase']!=case: return False
    digests=value['toolDigests']
    if digests is not None and (type(digests) is not dict or set(digests)!=set(TOOLS) or not all(type(v) is str and re.fullmatch(r'[0-9a-f]{64}',v) for v in digests.values()) or value['selectedInputs']!='held-and-rechecked'): return False
    old={k:v for k,v in value.items() if k not in ('requestedCase','toolDigests')};old['schema']='service-lasso.reader-msvc-cleanup-detail.v1'
    return base.valid(old)

def main():
    parser=argparse.ArgumentParser();names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--rust-digest',required=True);parser.add_argument('--case',choices=sorted(CASES),required=True);parser.add_argument('--child',action='store_true');args=parser.parse_args()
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
        result=run(args.case,helper,tuple(getattr(args,n.replace('-','_')) for n in names),args.rust_digest,HeldImage,bound,discover,HeldDirectories,HeldNativeImage,HeldDataFile,helper.OwnedJob,Held,probe)
        print(json.dumps(result,sort_keys=True))
        return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child','--case',args.case]
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    command.extend(['--rust-digest',args.rust_digest]);result=None
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        if len(child.stdout)<=4096: result=json.loads(child.stdout,object_pairs_hook=stage.control.cargo_observation.unique)
        if not valid(result,args.case) or (child.returncode==0)!=(result['outcome']=='built' and result['cleanup']=='observed'): result=None
    except (OSError,ValueError,subprocess.SubprocessError): pass
    if result is None: result=unavailable(args.case)
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
if __name__=='__main__': raise SystemExit(main())
