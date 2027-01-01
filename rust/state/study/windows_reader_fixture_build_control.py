"""Closed generated fixture build result; source provenance remains external."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

HEX=re.compile(r'^[0-9a-f]{64}$')
KEYS={'schema','qualified','sourceBinding','outcome','processTreeExit','imageSha256'}

def unique(pairs):
    result={}
    for key,value in pairs:
        if key in result: raise ValueError('duplicate')
        result[key]=value
    return result

def receipt(code,raw):
    try: value=json.loads(raw,object_pairs_hook=unique) if len(raw)<=4096 else None
    except (ValueError,TypeError,UnicodeError): value=None
    if (type(code) is int and code==0 and type(value) is dict and set(value)==KEYS
            and value['schema']=='service-lasso.reader-fixture-build.v1' and value['qualified'] is False
            and value['sourceBinding']=='unverified' and value['outcome']=='built'
            and value['processTreeExit']=='verified' and type(value['imageSha256']) is str
            and HEX.fullmatch(value['imageSha256'])):
        return value
    return {'schema':'service-lasso.reader-fixture-build.v1','qualified':False,
            'sourceBinding':'unverified','outcome':'unavailable','processTreeExit':'unverified'}

def main():
    parser=argparse.ArgumentParser()
    names=('source','target','build-dir','cargo','cargo-digest','cargo-home','scratch')
    for name in names:parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true')
    args=parser.parse_args()
    if args.child:
        import platform
        from windows_reader_image import HeldImage
        from windows_reader_image_policy import MAX_IMAGE
        from windows_reader_fixture_build import build
        image=build(args.source,args.target,args.build_dir,args.cargo,args.cargo_digest,args.cargo_home,args.scratch)
        with image.open('rb') as stream:data=stream.read(MAX_IMAGE+1)
        if not 0<len(data)<=MAX_IMAGE:raise ValueError('image unavailable')
        digest=hashlib.sha256(data).hexdigest()
        held=HeldImage(image,digest,platform.machine())
        try:held.verify()
        finally:held.close()
        print(json.dumps({'schema':'service-lasso.reader-fixture-build.v1','qualified':False,
                          'sourceBinding':'unverified','outcome':'built','processTreeExit':'verified',
                          'imageSha256':digest},sort_keys=True))
        return 0
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        result=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL,timeout=750,check=False)
        output=receipt(result.returncode,result.stdout)
    except (OSError,subprocess.SubprocessError):output=receipt(None,b'')
    print(json.dumps(output,sort_keys=True))
    return 0 if output['outcome']=='built' else 1

if __name__=='__main__':raise SystemExit(main())
