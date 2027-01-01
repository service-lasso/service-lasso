"""Project the generated child reopen return into fixed categories."""
import argparse
import importlib.util
import json
import re
from pathlib import Path

spec = importlib.util.spec_from_file_location('child_receipt', Path(__file__).resolve().parents[1] / 'mutex_2804_child_attribution' / 'receipt.py')
child = importlib.util.module_from_spec(spec)
spec.loader.exec_module(child)
MARKER = re.compile(r'^MUTEX_REOPEN=(success|error-5|error-6|error-32|error-87|other)$')


def project(raw, build, test, host):
    base = child.project(raw, build, test, host)
    result = {'schema': 'service-lasso.mutex-2804-reopen.v1', 'host': host,
              'outcome': base['outcome'], 'stage': base['stage'], 'childStage': base['childStage'],
              'reopen': 'unavailable'}
    if len(raw) > 4 * 1024 * 1024 or build != 0:
        result['outcome'] = 'unavailable'
        return result
    lines = raw.decode('utf-8', errors='replace').replace('\r', '').splitlines()
    marked = [line for line in lines if 'MUTEX_REOPEN=' in line]
    if len(marked) != 1 or not MARKER.fullmatch(marked[0]):
        result['outcome'] = 'unavailable'
        return result
    category = MARKER.fullmatch(marked[0]).group(1)
    if category != 'success' and base['childStage'] != 'child-directory-reopen':
        result['outcome'] = 'unavailable'
        return result
    if category == 'success' and base['childStage'] not in child.EVENTS[9:]:
        result['outcome'] = 'unavailable'
        return result
    result['reopen'] = category
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--log', required=True)
    parser.add_argument('--build', type=int, required=True)
    parser.add_argument('--test', type=int, required=True)
    parser.add_argument('--host', required=True)
    args = parser.parse_args()
    try:
        with Path(args.log).open('rb') as source:
            result = project(source.read(4 * 1024 * 1024 + 1), args.build, args.test, args.host)
    except (OSError, ValueError):
        result = {'schema': 'service-lasso.mutex-2804-reopen.v1', 'host': args.host,
                  'outcome': 'unavailable', 'stage': 'unavailable', 'childStage': 'unavailable', 'reopen': 'unavailable'}
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'observed' else 1


if __name__ == '__main__': raise SystemExit(main())
