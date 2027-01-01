"""Same-root control using generated explicit-security seed files only."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_private_seed as seed
import windows_reader_seed_ab as base
import windows_reader_seed_ab_control as base_control

SCHEMA='service-lasso.reader-private-seed-ab.v1'

def run(args,backend,**kwargs):
    old=base.seed
    def private(root):return seed.create(root,backend)
    base.seed=private
    try:value=base.run(*args,**kwargs)
    finally:base.seed=old
    value['schema']=SCHEMA
    return value

def unavailable():
    value=base_control.unavailable();value['schema']=SCHEMA;return value

def receipt(code,raw):
    try:value=json.loads(raw,object_pairs_hook=base_control.unique) if isinstance(raw,bytes) and len(raw)<=4096 else None
    except (ValueError,UnicodeError,TypeError):value=None
    if type(value) is not dict or value.get('schema')!=SCHEMA:return unavailable()
    prior=dict(value,schema=base.SCHEMA)
    if base_control.receipt(code,json.dumps(prior).encode())['outcome']!='observed':return unavailable()
    return value

def main():
    parser=argparse.ArgumentParser();names=('scratch','current','current-digest','prior','prior-digest','source')
    for name in names:parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        from windows_reader_image import HeldImage
        from windows_snapshot import HeldChain,snapshot
        from windows_reader_fixture_run import created
        from windows_reader_job import OwnedJob,remaining
        from windows_reader_cleanup import settle
        from windows_reader_private_seed_native import Backend
        values=tuple(getattr(args,name.replace('-','_')) for name in names)
        value=run(values,Backend,image_factory=HeldImage,chain_factory=HeldChain,snapshotter=snapshot,creator=created,
                  job_factory=OwnedJob,remaining=remaining,settle=settle)
        print(json.dumps(value,sort_keys=True));return 0
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=240,check=False)
        result=receipt(child.returncode,child.stdout)
    except (OSError,subprocess.SubprocessError):result=unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='observed' else 1

if __name__=='__main__':raise SystemExit(main())
