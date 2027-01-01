"""Closed rustc version record; the selected image digest is checked by build control."""
import argparse
import json
import re
import sys


def project(raw, digest):
    if not isinstance(raw, bytes) or len(raw)>8192 or not re.fullmatch(r'[0-9a-f]{64}',digest):
        raise ValueError('toolchain record unavailable')
    try: lines=raw.decode('ascii',errors='strict').replace('\r','').splitlines()
    except UnicodeError: raise ValueError('toolchain record unavailable') from None
    def field(name):
        rows=[line[len(name)+2:] for line in lines if line.startswith(name+': ')]
        if len(rows)!=1: raise ValueError('toolchain record unavailable')
        return rows[0]
    release=field('release'); commit=field('commit-hash'); host=field('host')
    if (not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:[-+][a-zA-Z0-9.-]+)?',release)
            or not re.fullmatch(r'[0-9a-f]{40}',commit) or host!='aarch64-pc-windows-msvc'):
        raise ValueError('toolchain record unavailable')
    return {'schema':'service-lasso.reader-rust-toolchain.v1','qualified':False,
            'host':host,'release':release,'commit':commit,'imageSha256':digest}


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--digest',required=True);args=parser.parse_args()
    try: result=project(sys.stdin.buffer.read(8193),args.digest)
    except (OSError,ValueError):
        print(json.dumps({'schema':'service-lasso.reader-rust-toolchain.v1','qualified':False,'outcome':'unavailable'},sort_keys=True))
        return 1
    print(json.dumps(result,sort_keys=True));return 0

if __name__=='__main__':raise SystemExit(main())
