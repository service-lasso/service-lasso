"""Project one generated mutex test into a bounded, closed receipt."""
import argparse
import json
import re
from pathlib import Path


def project(raw, status, host):
    if host not in ('windows-x64', 'windows-arm64') or type(status) is not int:
        raise ValueError('invalid input')
    if len(raw) > 4 * 1024 * 1024:
        return {'schema': 'service-lasso.mutex-2804.v1', 'host': host, 'outcome': 'unavailable'}
    lines = raw.decode('utf-8', errors='replace').replace('\r', '').splitlines()
    marker = re.compile(r'^(?:test mutex_control::generated_mutex_mechanics \.\.\. )?MUTEX_2804=observed$')
    count = sum(bool(marker.fullmatch(line)) for line in lines)
    return {'schema': 'service-lasso.mutex-2804.v1', 'host': host,
            'outcome': 'observed' if status == 0 and count == 1 else 'unavailable'}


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
        result = {'schema': 'service-lasso.mutex-2804.v1', 'host': args.host, 'outcome': 'unavailable'}
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'observed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
