"""Generated current build: bounded fixed-text observation, no Cargo output."""
import argparse
import io
import json
from pathlib import Path
import subprocess
import sys
import time
import windows_reader_wait_attribution as wait
from windows_reader_stderr_capture import Capture
from windows_reader_stderr_classify import classify, PATTERNS

CATEGORIES = frozenset(PATTERNS) | {'other', 'multiple', 'unavailable'}


def child_build(helper, arguments):
    capture = None
    cleanup_uncertain = False
    deadline = time.monotonic() + 600
    original_job = helper.OwnedJob
    def captured_job(*args, **kwargs):
        nonlocal capture, cleanup_uncertain
        job = original_job(*args, **kwargs)
        try:
            capture = Capture([job.process.stderr], 262144)
            capture.start()
        except BaseException as primary:
            cleanup_error = None
            try:
                helper.settle(job, [job.bound])
            except BaseException as error:
                cleanup_uncertain = True
                cleanup_error = error
            if capture is not None:
                try: capture.finish(deadline, time.monotonic)
                except BaseException as error:
                    cleanup_uncertain = True
                    if cleanup_error is None: cleanup_error = error
            else:
                try: job.process.stderr.close()
                except BaseException as error:
                    cleanup_uncertain = True
                    if cleanup_error is None: cleanup_error = error
            if cleanup_error is not None: raise primary from cleanup_error
            raise
        return job
    helper.captured_job = captured_job
    sink = io.StringIO()
    code = wait.child_build(helper, arguments, sink)
    receipt = wait.project(sink.getvalue().encode('ascii'), code)
    category = 'unavailable'
    if capture is not None:
        try:
            (data,) = capture.finish(deadline, time.monotonic)
            if receipt['waitResult'] == 'nonzero' and receipt['cleanup'] == 'observed':
                category = classify(data)
        except BaseException:
            cleanup_uncertain = True
    if cleanup_uncertain:
        receipt['cleanup'] = 'unverified'
        receipt['outcome'] = 'unavailable'
        category = 'unavailable'
    return {'schema': 'service-lasso.reader-stderr-attribution.v1', 'qualified': False,
            'outcome': receipt['outcome'], 'stage': receipt['stage'],
            'waitResult': receipt['waitResult'], 'cleanup': receipt['cleanup'],
            'stderrText': category}


def valid(value):
    return (type(value) is dict and set(value) == {'schema', 'qualified', 'outcome', 'stage', 'waitResult', 'cleanup', 'stderrText'}
            and all(type(value[key]) is str for key in ('schema','outcome','stage','waitResult','cleanup','stderrText'))
            and value['schema'] == 'service-lasso.reader-stderr-attribution.v1' and value['qualified'] is False
            and value['outcome'] in ('built', 'unavailable')
            and value['stage'] in (*wait.base.PRIMARY, 'unavailable')
            and value['waitResult'] in ('zero', 'nonzero', 'timeout', 'other', 'unavailable')
            and value['cleanup'] in ('observed', 'unverified') and value['stderrText'] in CATEGORIES
            and (value['outcome'] != 'built' or (value['waitResult'] == 'zero' and value['cleanup'] == 'observed' and value['stderrText'] == 'unavailable'))
            and (value['stderrText'] == 'unavailable' or
                 (value['waitResult'] == 'nonzero' and value['cleanup'] == 'observed')))


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result: raise ValueError('duplicate')
        result[key] = value
    return result


def main():
    parser = argparse.ArgumentParser()
    names = ('source', 'target', 'build-dir', 'cargo', 'cargo-digest', 'cargo-home', 'scratch')
    for name in names: parser.add_argument('--' + name, required=True)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    if args.child:
        import windows_reader_fixture_build_stderr as helper
        result = child_build(helper, tuple(getattr(args, name.replace('-', '_')) for name in names))
        print(json.dumps(result, sort_keys=True))
        return 0 if result['outcome'] == 'built' and result['cleanup'] == 'observed' else 1
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child']
    for name in names: command.extend(['--' + name, getattr(args, name.replace('-', '_'))])
    result = None
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, timeout=750, check=False)
        if len(child.stdout) <= 4096:
            result = json.loads(child.stdout, object_pairs_hook=unique)
        if not valid(result) or (child.returncode == 0) != (result['outcome'] == 'built' and result['cleanup'] == 'observed'):
            result = None
    except (OSError, ValueError, subprocess.SubprocessError): pass
    if result is None:
        result = {'schema': 'service-lasso.reader-stderr-attribution.v1', 'qualified': False,
                  'outcome': 'unavailable', 'stage': 'unavailable', 'waitResult': 'unavailable',
                  'cleanup': 'unverified', 'stderrText': 'unavailable'}
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' and result['cleanup'] == 'observed' else 1

if __name__ == '__main__': raise SystemExit(main())
