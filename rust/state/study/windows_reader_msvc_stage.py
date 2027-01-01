"""Closed stage-only observation of the reviewed constructed MSVC control."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_msvc_control as control

STAGES = frozenset({'cargo-image','discover','root-directories','version-selection','selection',
                    'selected-directories','compiler-image','linker-image','rustc-image',
                    'vc-archive','um-archive','ucrt-archive','bound-recheck','after-bound',
                    'cargo-build','complete','unavailable'})

class Observer:
    def __init__(self): self.last='unavailable'; self.failed=None; self.broken=False
    def note(self, stage):
        if stage not in STAGES: raise ValueError('stage unavailable')
        self.last=stage
    def safe(self, stage):
        try: self.note(stage)
        except BaseException: self.broken=True
    def call(self, stage, fn, *args, **kwargs):
        self.safe(stage)
        try: return fn(*args, **kwargs)
        except BaseException:
            if self.failed is None: self.failed=stage
            raise


def run(helper, arguments, rust_digest, cargo_factory, bound_module, discover, directories, image, data, observer):
    original_construct=bound_module.construct.construct
    original_select=bound_module.selection.select
    directory_names=iter(('root-directories','selected-directories'))
    image_names=iter(('compiler-image','linker-image','rustc-image'))
    data_names=iter(('vc-archive','um-archive','ucrt-archive'))
    def wrapped_construct(*args,**kwargs): return observer.call('version-selection',original_construct,*args,**kwargs)
    def wrapped_select(*args,**kwargs): return observer.call('selection',original_select,*args,**kwargs)
    def wrapped_discover(*args,**kwargs): return observer.call('discover',discover,*args,**kwargs)
    def wrapped_directories(*args,**kwargs): return observer.call(next(directory_names),directories,*args,**kwargs)
    def wrapped_image(*args,**kwargs): return observer.call(next(image_names),image,*args,**kwargs)
    def wrapped_data(*args,**kwargs): return observer.call(next(data_names),data,*args,**kwargs)
    def wrapped_cargo(*args,**kwargs): return observer.call('cargo-image',cargo_factory,*args,**kwargs)
    class ObservedBound(bound_module.BoundEnvironment):
        def verify(self): return observer.call('bound-recheck',super().verify)
    def bound_factory(rust_bin):
        value=observer.call('after-bound',ObservedBound,rust_bin,discover=wrapped_discover,
                            directories=wrapped_directories,image=wrapped_image,data=wrapped_data)
        observer.safe('after-bound')
        return value
    original_child=control.cargo_observation.child_build
    def child_build(*args,**kwargs): return observer.call('cargo-build',original_child,*args,**kwargs)
    try:
        bound_module.construct.construct=wrapped_construct
        bound_module.selection.select=wrapped_select
        control.cargo_observation.child_build=child_build
        result=control.run_bound(helper,arguments,rust_digest,wrapped_cargo,bound_factory)
    finally:
        bound_module.construct.construct=original_construct
        bound_module.selection.select=original_select
        control.cargo_observation.child_build=original_child
    stage=observer.failed or ('complete' if result['selectedInputs']=='held-and-rechecked' else observer.last)
    if observer.broken or stage not in STAGES: return unavailable()
    result['schema']='service-lasso.reader-msvc-stage.v1';result['prerequisiteStage']=stage
    return result


def unavailable():
    result=control.unavailable();result['schema']='service-lasso.reader-msvc-stage.v1'
    result['prerequisiteStage']='unavailable';return result


def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()) or value['prerequisiteStage'] not in STAGES:
        return False
    original={key:item for key,item in value.items() if key!='prerequisiteStage'}
    original['schema']=control.SCHEMA
    return (value['schema']=='service-lasso.reader-msvc-stage.v1' and control.valid(original)
            and ((value['selectedInputs']=='held-and-rechecked') == (value['prerequisiteStage']=='complete')))


def main():
    parser=argparse.ArgumentParser();names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--rust-digest',required=True);parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        import windows_reader_fixture_build_msvc as helper
        import windows_reader_msvc_bound as bound
        from windows_reader_image import HeldImage
        from windows_reader_msvc_discovery import discover
        from windows_reader_msvc_held import HeldDataFile, HeldDirectories, HeldNativeImage
        result=run(helper,tuple(getattr(args,name.replace('-','_')) for name in names),args.rust_digest,
                   HeldImage,bound,discover,HeldDirectories,HeldNativeImage,HeldDataFile,Observer())
        print(json.dumps(result,sort_keys=True))
        return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    command.extend(['--rust-digest',args.rust_digest])
    result=None
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        if len(child.stdout)<=4096: result=json.loads(child.stdout,object_pairs_hook=control.cargo_observation.unique)
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='built' and result['cleanup']=='observed'):
            result=None
    except (OSError,ValueError,subprocess.SubprocessError): pass
    if result is None: result=unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='built' and result['cleanup']=='observed' else 1

if __name__=='__main__': raise SystemExit(main())
