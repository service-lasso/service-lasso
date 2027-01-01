"""Generated current-only build with held constructed MSVC inputs."""
import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import windows_reader_cargo_flags as flags
import windows_reader_cargo_observation as cargo_observation
import windows_reader_msvc_construct as construct

SCHEMA = 'service-lasso.reader-msvc-control.v1'


def unavailable():
    return {'schema':SCHEMA,'qualified':False,'outcome':'unavailable','stage':'unavailable',
            'waitResult':'unavailable','cleanup':'unverified','stderrFlags':flags.unavailable(),
            'selectedInputs':'unavailable','environment':'constructed'}


def run_bound(helper, arguments, rust_digest, cargo_factory, bound_factory):
    result=unavailable(); cargo=None; bound=None; verified=False; close_failed=False
    try:
        cargo_path=Path(arguments[3]); cargo_digest=arguments[4]
        if (not cargo_path.is_absolute() or type(rust_digest) is not str
                or not re.fullmatch(r'[0-9a-f]{64}',rust_digest)):
            raise ValueError('toolchain unavailable')
        cargo=cargo_factory(cargo_path,cargo_digest,'arm64')
        bound=bound_factory(str(cargo_path.parent))
        if bound.rust_digest != rust_digest: raise ValueError('toolchain unavailable')
        bound.verify(); cargo.verify()
        helper.msvc_environment=lambda:construct.compose(os.environ,helper.ENVIRONMENT,bound.values)
        result=cargo_observation.child_build(helper,arguments)
        bound.verify(); cargo.verify()
        verified=True
    except BaseException:
        result=unavailable()
    finally:
        for item in (bound,cargo):
            if item is not None:
                try: item.close()
                except BaseException: close_failed=True
    if not verified or close_failed:
        return unavailable()
    result['schema']=SCHEMA
    result['selectedInputs']='held-and-rechecked'
    result['environment']='constructed'
    return result


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()): return False
    if value['schema'] != SCHEMA or value['environment'] != 'constructed': return False
    if value['selectedInputs'] not in ('held-and-rechecked','unavailable'): return False
    original={key:entry for key,entry in value.items() if key not in ('selectedInputs','environment')}
    original['schema']='service-lasso.reader-cargo-observation.v1'
    if not cargo_observation.valid(original): return False
    return (value['selectedInputs']=='held-and-rechecked' or
            (value['outcome']=='unavailable' and value['cleanup']=='unverified'
             and value['stderrFlags']==flags.unavailable()))


def main():
    parser=argparse.ArgumentParser()
    names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--rust-digest',required=True)
    parser.add_argument('--child',action='store_true')
    args=parser.parse_args()
    if args.child:
        import windows_reader_fixture_build_msvc as helper
        from windows_reader_image import HeldImage
        from windows_reader_msvc_bound import BoundEnvironment
        from windows_reader_msvc_discovery import discover
        from windows_reader_msvc_held import HeldDataFile, HeldDirectories, HeldNativeImage
        def bound_factory(rust_bin):
            return BoundEnvironment(rust_bin,discover=discover,directories=HeldDirectories,
                                    image=HeldNativeImage,data=HeldDataFile)
        result=run_bound(helper,tuple(getattr(args,name.replace('-','_')) for name in names),
                         args.rust_digest,HeldImage,bound_factory)
        print(json.dumps(result,sort_keys=True))
        return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    command.extend(['--rust-digest',args.rust_digest])
    result=None
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL,timeout=750,check=False)
        if len(child.stdout)<=4096:
            result=json.loads(child.stdout,object_pairs_hook=cargo_observation.unique)
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='built' and result['cleanup']=='observed'):
            result=None
    except (OSError,ValueError,subprocess.SubprocessError): pass
    if result is None: result=unavailable()
    print(json.dumps(result,sort_keys=True))
    return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1

if __name__=='__main__': raise SystemExit(main())
