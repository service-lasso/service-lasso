"""Closed generated Windows directory publication observation."""
import argparse
import json
import re
from pathlib import Path


def project(raw, status, host):
    if host != 'windows-arm64' or type(status) is not int: raise ValueError('input')
    result = {'schema':'service-lasso.directory-publication-2804.v1','host':host,
              'outcome':'unavailable','interruption':'unavailable','fixture':'runner-teardown'}
    if len(raw) > 4 * 1024 * 1024: return result
    lines = raw.decode('utf-8',errors='replace').replace('\r','').splitlines()
    marker = 'DIRECTORY_PUBLICATION=observed;interruption=unavailable;fixture=retained'
    case = re.compile(r'^test generated_nonempty_directory_publication \.\.\. (?:ok)?$')
    summary = re.compile(r'^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in [0-9.]+s$')
    if (status == 0 and lines.count(marker) == 1 and sum(bool(case.fullmatch(line)) for line in lines) == 1
            and sum(bool(summary.fullmatch(line)) for line in lines) == 1):
        result['outcome'] = 'observed'
        result['fixture'] = 'retained'
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--log',required=True); parser.add_argument('--status',type=int,required=True)
    parser.add_argument('--host',required=True); args = parser.parse_args()
    try:
        with Path(args.log).open('rb') as source:
            result = project(source.read(4 * 1024 * 1024 + 1),args.status,args.host)
    except (OSError,ValueError):
        result = {'schema':'service-lasso.directory-publication-2804.v1','host':args.host,
                  'outcome':'unavailable','interruption':'unavailable','fixture':'runner-teardown'}
    print(json.dumps(result,sort_keys=True))
    return 0 if result['outcome'] == 'observed' else 1

if __name__ == '__main__': raise SystemExit(main())
