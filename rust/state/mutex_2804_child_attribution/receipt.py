"""Project only fixed independent-child stage labels into a closed receipt."""
import argparse
import importlib.util
import json
import re
from pathlib import Path

spec = importlib.util.spec_from_file_location('parent_receipt', Path(__file__).resolve().parents[1] / 'mutex_2804_attribution' / 'receipt.py')
parent = importlib.util.module_from_spec(spec)
spec.loader.exec_module(parent)
EVENTS = ('parent-duplicate', 'parent-spawn', 'parent-spawned', 'parent-signal', 'child-start',
          'child-capability', 'child-directory', 'child-directory-identity', 'child-directory-reopen',
          'child-directory-recheck', 'child-mutex', 'child-acquire', 'child-release', 'child-signal', 'parent-exit')
MARKER = re.compile(r'^MUTEX_CHILD=([a-z-]+)$')


def project(raw, build, test, host):
    base = parent.project(raw, build, test, host)
    result = {'schema': 'service-lasso.mutex-2804-child-attribution.v1', 'host': host,
              'outcome': 'unavailable', 'stage': base['stage'], 'childStage': 'unavailable'}
    if len(raw) > 4 * 1024 * 1024 or build != 0:
        return result
    lines = raw.decode('utf-8', errors='replace').replace('\r', '').splitlines()
    marked = [line for line in lines if 'MUTEX_CHILD=' in line]
    if any(not MARKER.fullmatch(line) for line in marked):
        return result
    events = [MARKER.fullmatch(line).group(1) for line in marked]
    if events != list(EVENTS[:len(events)]) or len(events) > len(EVENTS):
        return result
    if events:
        result['childStage'] = events[-1]
    if base['outcome'] == 'observed' and events == list(EVENTS):
        result['outcome'] = 'observed'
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
        result = {'schema': 'service-lasso.mutex-2804-child-attribution.v1', 'host': args.host,
                  'outcome': 'unavailable', 'stage': 'unavailable', 'childStage': 'unavailable'}
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'observed' else 1


if __name__ == '__main__': raise SystemExit(main())
