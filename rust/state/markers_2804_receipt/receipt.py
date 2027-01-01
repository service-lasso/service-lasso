"""Closed Windows subset receipt; redirect and unreadable are unavailable."""
import argparse
import json
import re
from pathlib import Path


def project(raw, status, host):
    if host != 'windows-arm64' or type(status) is not int:
        raise ValueError('input')
    result = {'schema':'service-lasso.marker-2804.v1','host':host,'outcome':'unavailable',
              'redirected':'unavailable','unreadable':'unavailable'}
    if len(raw) > 4 * 1024 * 1024:
        return result
    lines = raw.decode('utf-8', errors='replace').replace('\r', '').splitlines()
    case = re.compile(r'^test generated_read_only_marker_baseline \.\.\. ok$')
    summary = re.compile(r'^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in [0-9.]+s$')
    if status == 0 and sum(bool(case.fullmatch(line)) for line in lines) == 1 and sum(bool(summary.fullmatch(line)) for line in lines) == 1:
        result['outcome'] = 'observed-subset'
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--log', required=True)
    parser.add_argument('--status', type=int, required=True)
    parser.add_argument('--host', required=True)
    args = parser.parse_args()
    try:
        with Path(args.log).open('rb') as source:
            result = project(source.read(4 * 1024 * 1024 + 1), args.status, args.host)
    except (OSError, ValueError):
        result = {'schema':'service-lasso.marker-2804.v1','host':args.host,'outcome':'unavailable',
                  'redirected':'unavailable','unreadable':'unavailable'}
    print(json.dumps(result,sort_keys=True))
    return 0 if result['outcome'] == 'observed-subset' else 1


if __name__ == '__main__': raise SystemExit(main())
