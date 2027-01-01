"""Closed stage attribution for the generated mutex control."""
import argparse
import json
import re
from pathlib import Path

STAGES = ('fixture', 'snapshot-controls', 'workspace', 'root-identity', 'snapshot-before',
          'mutex-create', 'independent-child', 'contender-child', 'recursive', 'wrong-thread',
          'normal-exit', 'abandonment', 'revalidation', 'ambiguity', 'complete')
MARKER = re.compile(r'^(?:test mutex_control::generated_mutex_mechanics \.\.\. )?MUTEX_STAGE=([a-z-]+)$')
SUCCESS = re.compile(r'^(?:test mutex_control::generated_mutex_mechanics \.\.\. )?MUTEX_2804=observed$')


def project(raw, build, test, host):
    if host not in ('windows-x64', 'windows-arm64') or type(build) is not int or type(test) is not int:
        raise ValueError('input')
    result = {'schema': 'service-lasso.mutex-2804-attribution.v1', 'host': host,
              'outcome': 'unavailable', 'stage': 'unavailable'}
    if build != 0:
        result['stage'] = 'build'
        return result
    if len(raw) > 4 * 1024 * 1024:
        return result
    lines = raw.decode('utf-8', errors='replace').replace('\r', '').splitlines()
    marked = [line for line in lines if 'MUTEX_STAGE=' in line]
    if any(not MARKER.fullmatch(line) for line in marked):
        return result
    events = [MARKER.fullmatch(line).group(1) for line in marked]
    if events != list(STAGES[:len(events)]) or len(events) > len(STAGES):
        return result
    if not events:
        result['stage'] = 'test-start'
        return result
    result['stage'] = events[-1]
    if test == 0 and events == list(STAGES) and sum(bool(SUCCESS.fullmatch(line)) for line in lines) == 1:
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
        result = {'schema': 'service-lasso.mutex-2804-attribution.v1', 'host': args.host,
                  'outcome': 'unavailable', 'stage': 'unavailable'}
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'observed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
