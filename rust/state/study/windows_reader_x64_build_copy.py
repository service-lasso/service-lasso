"""Same-child generated x64 build and strict output copy; no source claim."""
import argparse
import json
from pathlib import Path
import platform
import subprocess
import sys
import windows_reader_generated_copy as copy
from windows_reader_held_build_image import unique


def run(helper,args,directories,source_factory,image_factory,writer_identity,machine):
    result=copy.unavailable();old_job=helper.OwnedJob;forced=False
    def factory(*a,**kw):
        nonlocal forced
        job=old_job(*a,**kw);original=job.abort
        def abort(*args,**kwargs):
            nonlocal forced
            forced=True
            return original(*args,**kwargs)
        job.abort=abort
        return job
    try:
        if machine.lower() not in ('amd64','x86_64'):raise ValueError('host unavailable')
        helper.OwnedJob=factory
        output=helper.build(*args)
        if forced or Path(output)!=Path(args[1])/'debug'/'state-fixture.exe':raise ValueError('build unavailable')
        links,digest=copy.copy_output(args[1],args[6],directories,source_factory,image_factory,writer_identity,machine)
        result.update(outcome='built',processTreeExit='verified',sourceLinks=links,imageSha256=digest)
    except BaseException:result=copy.unavailable()
    finally:helper.OwnedJob=old_job
    return result


def valid(value):
    if type(value) is not dict or set(value)!=set(copy.unavailable()):return False
    if value==copy.unavailable():return True
    import re
    return (value['schema']==copy.SCHEMA and value['qualified'] is False and value['sourceBinding']=='unverified'
            and value['outcome']=='built' and value['processTreeExit']=='verified' and value['sourceLinks'] in ('one','multiple')
            and type(value['imageSha256']) is str and re.fullmatch(r'[0-9a-f]{64}',value['imageSha256']) is not None)


def main():
    parser=argparse.ArgumentParser();names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names:parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        import msvcrt
        import windows_reader_fixture_build as helper
        from windows_reader_image import HeldImage
        from windows_reader_generated_source import GeneratedSource
        from windows_reader_msvc_held import HeldDirectories
        def writer_identity(writer):
            borrowed=HeldImage.__new__(HeldImage);borrowed.handle=msvcrt.get_osfhandle(writer.fileno())
            return borrowed._identity()
        values=tuple(getattr(args,name.replace('-','_')) for name in names)
        result=run(helper,values,HeldDirectories,GeneratedSource,HeldImage,writer_identity,platform.machine())
        print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='built' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        value=json.loads(child.stdout,object_pairs_hook=unique) if len(child.stdout)<=4096 else None
        if not valid(value) or (child.returncode==0)!=(value['outcome']=='built'):value=None
    except (OSError,ValueError,subprocess.SubprocessError):value=None
    if value is None:value=copy.unavailable()
    print(json.dumps(value,sort_keys=True));return 0 if value['outcome']=='built' else 1

if __name__=='__main__':raise SystemExit(main())
