"""Closed one-case native Job control; no historical reader is launched."""
import json
from pathlib import Path
import subprocess
import sys

EXPECTED = {'schema':'service-lasso.reader-job-control.v1', 'qualified':False,
            'controllerDeathTreeExit':True}

def unique(pairs):
    value = {}
    for key, item in pairs:
        if key in value: raise ValueError('duplicate')
        value[key] = item
    return value

def receipt(code, raw):
    try:
        value = json.loads(raw, object_pairs_hook=unique) if len(raw) <= 4096 else None
    except (UnicodeError, ValueError, TypeError):
        value = None
    if (type(code) is int and code == 0 and isinstance(value, dict)
            and set(value) == set(EXPECTED) and value['schema'] == EXPECTED['schema']
            and value['qualified'] is False and value['controllerDeathTreeExit'] is True):
        return {'schema':'service-lasso.reader-job-observation.v1','qualified':False,
                'outcome':'observed','cleanup':'verified'}
    return {'schema':'service-lasso.reader-job-observation.v1','qualified':False,
            'outcome':'unavailable','cleanup':'unverified'}

def main():
    try:
        result = subprocess.run([sys.executable, '-B', str(Path(__file__).with_name('test_windows_reader_job_native.py'))],
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                timeout=180, check=False)
        observed = receipt(result.returncode, result.stdout)
    except (OSError, subprocess.SubprocessError):
        observed = receipt(None, b'')
    print(json.dumps(observed, sort_keys=True))
    return 0 if observed['outcome'] == 'observed' else 1

if __name__ == '__main__': raise SystemExit(main())
