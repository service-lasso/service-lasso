"""Fixed categories for an existing closed reader response; never raw output."""
import argparse
import json
import re
from pathlib import Path
import subprocess
import sys
import windows_reader_phase_detail as base
import windows_reader_phase_policy as policy
import windows_reader_msvc_stage as stage

SCHEMA='service-lasso.reader-windows-response-detail.v1'
CLASSES=('Missing','Current','Legacy','Corrupt','UnsupportedOld','UnsupportedNew','Redirected','Oversized','Untrusted')
ERRORS={b'workspace lease is already held':'busy',b'unsafe, redirected or replaced state path':'unsafe',
        b'state owner or write permissions are untrusted':'owner',b'state exceeds quota':'quota',
        b'invalid or corrupt state':'corrupt',b'unsupported schema':'unsupported'}


def unknown(): return {'exit':'unavailable','stdout':'unavailable','stderr':'unavailable','classifications':None}


def classify(code,stdout,stderr):
    if type(code) is not int or not isinstance(stdout,bytes) or not isinstance(stderr,bytes) or len(stdout)>4096 or len(stderr)>4096:
        return unknown()
    result={'exit':'zero' if code==0 else 'one' if code==1 else 'other',
            'stdout':'empty' if not stdout else 'other','stderr':'empty' if not stderr else 'other','classifications':None}
    if stdout:
        try:
            values=json.loads(stdout.decode('utf-8'))
            if type(values) is list and len(values)==5 and all(type(item) is str and item in CLASSES for item in values):
                result['stdout']='known-five';result['classifications']=values
        except (ValueError,UnicodeError): pass
    if stderr:
        lines=(b'\n',b'\r\n')
        for raw,label in ERRORS.items():
            if stderr in tuple(raw+ending for ending in lines): result['stderr']=label;break
        else:
            if re.fullmatch(rb'Windows [A-Za-z0-9_]+ failed \([0-9]+\)\r?\n',stderr): result['stderr']='windows-api'
            elif stderr.startswith(b'state IO: ') and stderr.endswith(b'\n') and b'\n' not in stderr[:-1]: result['stderr']='io'
    return result


def observe(args, **kwargs):
    captured=unknown();original=base.runner.policy.response
    def response(phase,code,stdout,stderr):
        nonlocal captured
        try: captured=classify(code,stdout,stderr)
        except BaseException: captured=unknown()
        return original(phase,code,stdout,stderr)
    base.runner.policy.response=response
    try: result=base.observe(args,**kwargs)
    finally: base.runner.policy.response=original
    if result['failureStage']!='response': captured=unknown()
    result['schema']=SCHEMA;result['response']=captured
    return result


def unavailable():
    result=base.unavailable();result['schema']=SCHEMA;result['response']=unknown();return result


def valid(value):
    if type(value) is not dict or set(value)!=set(unavailable()) or value.get('schema')!=SCHEMA:return False
    response=value['response'];original={k:v for k,v in value.items() if k!='response'};original['schema']=base.SCHEMA
    if not base.valid(original) or type(response) is not dict or set(response)!=set(unknown()):return False
    if response['exit'] not in ('unavailable','zero','one','other') or response['stdout'] not in ('unavailable','empty','other','known-five') or response['stderr'] not in ('unavailable','empty','other','busy','unsafe','owner','quota','corrupt','unsupported','windows-api','io'):return False
    values=response['classifications']
    if response['stdout']=='known-five':
        if type(values) is not list or len(values)!=5 or any(type(item) is not str or item not in CLASSES for item in values):return False
    elif values is not None:return False
    if response!=unknown() and (value['failureStage']!='response' or 'unavailable' in (response['exit'],response['stdout'],response['stderr'])):return False
    return True


def main():
    parser=argparse.ArgumentParser();names=('scratch','current','current-digest','prior','prior-digest','source')
    for name in names:parser.add_argument('--'+name,required=True)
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
        except BaseException:result=unavailable()
        print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        result=json.loads(child.stdout,object_pairs_hook=stage.control.cargo_observation.unique) if len(child.stdout)<=4096 else None
        if not valid(result) or (child.returncode==0)!=(result['outcome']=='matched'):result=None
    except (OSError,ValueError,subprocess.SubprocessError):result=None
    if result is None:result=unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1

if __name__=='__main__':raise SystemExit(main())
