"""Fixed wait category for the generated current-source build only."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_build_attribution as base

WAIT = {'wait-result-zero', 'wait-result-nonzero', 'wait-result-timeout', 'wait-result-other'}


def project(raw, code):
    unknown = {'schema': 'service-lasso.reader-wait-attribution.v1', 'qualified': False,
               'outcome': 'unavailable', 'stage': 'unavailable', 'cleanup': 'unverified',
               'waitResult': 'unavailable'}
    if not isinstance(raw, bytes) or len(raw) > base.LIMIT or not raw.endswith(b'\n'):
        return unknown
    try: lines = raw.decode('ascii').splitlines()
    except UnicodeError: return unknown
    indexes = [i for i, line in enumerate(lines) if line in WAIT]
    if len(indexes) > 1: return unknown
    wait_result = 'unavailable'
    if indexes:
        index = indexes[0]
        if index == 0 or lines[index - 1] != 'wait-enter': return unknown
        wait_result = lines.pop(index).removeprefix('wait-result-')
    projected = base.project(('\n'.join(lines) + '\n').encode(), code)
    if projected['stage'] == 'unavailable': return unknown
    if wait_result == 'zero' and 'wait-done' not in lines: return unknown
    if wait_result in ('nonzero', 'timeout', 'other') and 'wait-done' in lines: return unknown
    if projected['outcome'] == 'built' and wait_result != 'zero': return unknown
    return {'schema': unknown['schema'], 'qualified': False, 'outcome': projected['outcome'],
            'stage': projected['stage'], 'cleanup': projected['cleanup'], 'waitResult': wait_result}


def child_build(helper, arguments, sink):
    original_events = base.EVENTS
    base.EVENTS = original_events | WAIT
    def observed(process, timeout):
        try:
            value = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            helper.mark('wait-result-timeout')
            raise
        except BaseException:
            helper.mark('wait-result-other')
            raise
        helper.mark('wait-result-zero' if type(value) is int and value == 0 else
                    'wait-result-nonzero' if type(value) is int else 'wait-result-other')
        return value
    helper.wait_observed = observed
    try: return base.child_build(helper, arguments, sink)
    finally: base.EVENTS = original_events


def main():
    parser = argparse.ArgumentParser()
    names = ('source', 'target', 'build-dir', 'cargo', 'cargo-digest', 'cargo-home', 'scratch')
    for name in names: parser.add_argument('--' + name, required=True)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    if args.child:
        import windows_reader_fixture_build_wait as helper
        return child_build(helper, tuple(getattr(args, name.replace('-', '_')) for name in names), sys.stdout)
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child']
    for name in names: command.extend(['--' + name, getattr(args, name.replace('-', '_'))])
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, timeout=750, check=False)
        result = project(child.stdout, child.returncode)
    except (OSError, subprocess.SubprocessError): result = project(b'', None)
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' else 1

if __name__ == '__main__': raise SystemExit(main())
