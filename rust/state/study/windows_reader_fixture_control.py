"""Closed generated create-only fixture comparison; source provenance is external."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

EXPECTED_KEYS={'schema','qualified','sourceBinding','outcome','fixture','readerInspection'}

def unique(pairs):
    result={}
    for key,value in pairs:
        if key in result: raise ValueError('duplicate')
        result[key]=value
    return result

def receipt(code, raw):
    try:
        value=json.loads(raw,object_pairs_hook=unique) if len(raw)<=4096 else None
    except (UnicodeError,ValueError,TypeError):
        value=None
    if (type(code) is int and code==0 and type(value) is dict and set(value)==EXPECTED_KEYS
            and value['schema']=='service-lasso.reader-fixture-comparison.v1'
            and value['qualified'] is False and value['sourceBinding']=='unverified'
            and value['outcome']=='matched' and value['fixture']=='retained'
            and value['readerInspection'] is False):
        return value
    return {'schema':'service-lasso.reader-fixture-comparison.v1','qualified':False,
            'sourceBinding':'unverified','outcome':'unavailable','fixture':'runner-teardown',
            'readerInspection':False}

def main():
    parser=argparse.ArgumentParser()
    for name in ('scratch','current','current-digest','prior','prior-digest','source'):
        parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true')
    args=parser.parse_args()
    if args.child:
        from windows_reader_fixture_run import compare
        value=compare(args.scratch,args.current,args.current_digest,args.prior,args.prior_digest,args.source)
        print(json.dumps(value,sort_keys=True))
        return 0
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in ('scratch','current','current-digest','prior','prior-digest','source'):
        command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        result=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL,timeout=180,check=False)
        output=receipt(result.returncode,result.stdout)
    except (OSError,subprocess.SubprocessError):
        output=receipt(None,b'')
    print(json.dumps(output,sort_keys=True))
    return 0 if output['outcome']=='matched' else 1

if __name__=='__main__':raise SystemExit(main())
