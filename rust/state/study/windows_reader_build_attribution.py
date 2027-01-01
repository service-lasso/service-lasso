"""Closed attribution for the generated-only fixture build diagnostic."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

PRIMARY = ('config', 'image', 'spawn', 'wait', 'job-empty')
CLEANUP = ('settlement', 'image-close')
EVENTS = frozenset(f'{stage}-{state}' for stage in (*PRIMARY, *CLEANUP)
                   for state in ('enter', 'done'))
LIMIT = 1024


def project(raw, code):
    """Return fixed labels only; malformed or partial output is unavailable."""
    result = {'schema': 'service-lasso.reader-build-attribution.v1',
              'qualified': False, 'outcome': 'unavailable',
              'stage': 'unavailable', 'cleanup': 'unverified'}
    if not isinstance(raw, bytes) or len(raw) > LIMIT or not raw.endswith(b'\n'):
        return result
    try:
        lines = raw.decode('ascii').splitlines()
    except UnicodeError:
        return result
    if not lines or lines[-1] not in ('returned', 'failed'):
        return result
    events = lines[:-1]
    if len(events) != len(set(events)) or any(event not in EVENTS for event in events):
        return result
    index = 0
    stage = 'unavailable'
    for name in PRIMARY:
        if index == len(events) or events[index] != name + '-enter':
            break
        stage = name
        index += 1
        if index == len(events) or events[index] != name + '-done':
            break
        index += 1
    if index < len(events):
        for name in CLEANUP:
            if index == len(events) or events[index] != name + '-enter':
                break
            index += 1
            if index == len(events) or events[index] != name + '-done':
                break
            index += 1
    if index != len(events):
        return result
    result['stage'] = stage
    # A settlement marker alone does not show a Job existed. Even a complete
    # cleanup sequence is only an observation of this helper's return path.
    if (events[-4:] == ['settlement-enter', 'settlement-done',
                        'image-close-enter', 'image-close-done']
            and 'spawn-done' in events):
        result['cleanup'] = 'observed'
    if (lines[-1] == 'returned' and code == 0 and
            events == [f'{name}-{state}' for name in PRIMARY
                       for state in ('enter', 'done')] +
                      [f'{name}-{state}' for name in CLEANUP
                       for state in ('enter', 'done')]):
        result['outcome'] = 'built'
    elif lines[-1] != 'failed' or code != 1:
        return {'schema': result['schema'], 'qualified': False,
                'outcome': 'unavailable', 'stage': 'unavailable',
                'cleanup': 'unverified'}
    return result


def child_build(helper, arguments, sink):
    # Observation is never allowed to interrupt the helper or its finally block.
    broken = False
    def mark(event):
        nonlocal broken
        if broken:
            return
        try:
            if event not in EVENTS:
                raise ValueError('event unavailable')
            sink.write(event + '\n')
            sink.flush()
        except BaseException:
            broken = True
    helper.mark = mark
    try:
        helper.build(*arguments)
        final = 'returned'
    except BaseException:
        final = 'failed'
    if broken:
        return 1
    try:
        sink.write(final + '\n')
        sink.flush()
    except BaseException:
        return 1
    return 0 if final == 'returned' else 1


def main():
    parser = argparse.ArgumentParser()
    for name in ('source', 'target', 'build-dir', 'cargo', 'cargo-digest', 'cargo-home', 'scratch'):
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    names = ('source', 'target', 'build_dir', 'cargo', 'cargo_digest', 'cargo_home', 'scratch')
    if args.child:
        import windows_reader_fixture_build_instrumented as helper
        return child_build(helper, tuple(getattr(args, name) for name in names), sys.stdout)
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child']
    for name in names:
        command.extend(['--' + name.replace('_', '-'), getattr(args, name)])
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, timeout=750, check=False)
        result = project(child.stdout, child.returncode)
    except (OSError, subprocess.SubprocessError):
        result = project(b'', None)
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' else 1

if __name__ == '__main__':
    raise SystemExit(main())
