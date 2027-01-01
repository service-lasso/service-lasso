"""Closed projection of a private generated Windows claim test log."""
import argparse
import json
import re
from pathlib import Path

STAGES=('root','open','identity','parent-lock','direct-refusal','contender-spawn',
        'contender-denial','parent-unlock','forced-holder-spawn','forced-holder-ready',
        'forced-contention','forced-exit','forced-reacquire','normal-holder-spawn',
        'normal-holder-ready','normal-release','final-identity','cleanup','complete')
NAMES={'type','identity','capability','role','pipe','child-observation','direct-invocation',
       'contender','contention','normal-close','final-identity'}
OS_ERRORS={1,5,6,32,33,87}
HOSTS={'windows-x64','windows-arm64','linux-x64'}
MAX=16*1024*1024


def project(raw,code,host):
    if len(raw)>MAX or type(code) is not int or not 0<=code<=255 or host not in HOSTS:
        raise ValueError('receipt unavailable')
    text=raw.decode('utf-8',errors='replace').replace('\r','')
    seen=[]; invalid=False
    for line in text.splitlines():
        if 'CLAIM_2804_STAGE=' in line:
            match=re.fullmatch(r'CLAIM_2804_STAGE=([a-z-]+)',line)
            if not match or len(seen)>=len(STAGES) or match.group(1)!=STAGES[len(seen)]:
                invalid=True;break
            seen.append(match.group(1))
    stage=seen[-1] if seen and not invalid else 'unavailable'
    markers=sum(bool(re.fullmatch(r'(?:test generated_directory_claim \.\.\. )?CLAIM_2804=observed',line))
                for line in text.splitlines())
    errors=[]
    for line in text.splitlines():
        if not line.startswith('Error: '): continue
        system=re.search(r'\bcode:\s*(\d+)\b',line)
        named=re.search(r'error:\s*"([a-z-]+)"',line)
        if system and int(system.group(1)) in OS_ERRORS: errors.append('os-'+system.group(1))
        elif named and named.group(1) in NAMES: errors.append(named.group(1))
        else: errors.append('unavailable')
    category=errors[0] if len(errors)==1 else 'unavailable'
    complete=not invalid and tuple(seen)==STAGES and code==0 and markers==1
    return {'schema':'service-lasso.claim-2804-diagnostic.v1','qualified':False,
            'productAuthority':False,'host':host,'outcome':'observed' if complete else 'unavailable',
            'stage':stage,'category':'none' if complete else category}


def main():
    p=argparse.ArgumentParser();p.add_argument('--log',type=Path,required=True)
    p.add_argument('--status',type=int,required=True);p.add_argument('--host',required=True)
    a=p.parse_args()
    try:
        if a.log.is_symlink() or not a.log.is_file() or a.log.stat().st_size>MAX: raise ValueError('unavailable')
        result=project(a.log.read_bytes(),a.status,a.host)
    except Exception:
        result={'schema':'service-lasso.claim-2804-diagnostic.v1','qualified':False,
                'productAuthority':False,'host':a.host if a.host in HOSTS else 'unavailable',
                'outcome':'unavailable','stage':'unavailable','category':'unavailable'}
    print(json.dumps(result,sort_keys=True))
    return 0 if result['outcome']=='observed' else 1


if __name__=='__main__': raise SystemExit(main())
