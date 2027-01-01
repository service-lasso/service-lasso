"""Closed, no-claim Windows checkout and native-host observation."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

FILES={'original':('rust/state/tests/directory_claim_2804.rs',
                   '07bcfcac6fff8735cf7d13d3f87f807ba8f182f7032d7926ea81af8a7db50ac2'),
       'instrumented':('rust/state/tests/directory_claim_2804_diagnostic.rs',
                       'e5ad11d70fb65e369924d66b2f6a6c5b92111d166baca413d08b754008f9015e')}
MAX=1024*1024


def command(args):
    try:
        result=subprocess.run(args,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL,timeout=15,check=True)
        if len(result.stdout)>MAX: return None
        return result.stdout
    except (OSError,subprocess.SubprocessError): return None


def line_endings(raw,pin):
    if not isinstance(raw,bytes) or len(raw)>MAX: return 'unavailable'
    digest=lambda value:hashlib.sha256(value).hexdigest()
    if digest(raw)==pin: return 'exact'
    if (b'\r\n' in raw and b'\r' not in raw.replace(b'\r\n',b'') and
            b'\n' not in raw.replace(b'\r\n',b'') and digest(raw.replace(b'\r\n',b'\n'))==pin):
        return 'crlf'
    return 'other'


def rust_host(raw):
    if not isinstance(raw,bytes) or len(raw)>MAX: return 'unavailable'
    rows=re.findall(rb'^host: ([a-z0-9_-]+)\r?$',raw,re.M)
    if len(rows)!=1: return 'unavailable'
    return 'expected' if rows[0]==b'aarch64-pc-windows-msvc' else 'other'


def observe(expected):
    head=command(['git','rev-parse','HEAD'])
    status=command(['git','status','--porcelain','--untracked-files=all'])
    host=command(['rustc','-vV'])
    source=('unavailable' if head is None or not re.fullmatch(r'[0-9a-f]{40}',expected or '') else
            'match' if head.strip().decode('ascii',errors='replace')==expected else 'mismatch')
    clean='unavailable' if status is None else 'clean' if not status else 'dirty'
    result={'schema':'service-lasso.claim-2804-prerequisite.v1','qualified':False,
            'productAuthority':False,'host':'windows-arm64','source':source,'worktree':clean,
            'rustHost':rust_host(host),'files':{}}
    for name,(path,pin) in FILES.items():
        blob=command(['git','show','HEAD:'+path])
        file=Path(path)
        try:
            raw=file.read_bytes() if not file.is_symlink() and file.is_file() and file.stat().st_size<=MAX else None
        except OSError: raw=None
        result['files'][name]={'blob':'unavailable' if blob is None else
            'match' if hashlib.sha256(blob).hexdigest()==pin else 'mismatch',
            'worktree':line_endings(raw,pin)}
    return result


def main():
    print(json.dumps(observe(os.environ.get('GITHUB_SHA','')),sort_keys=True))


if __name__=='__main__': main()
