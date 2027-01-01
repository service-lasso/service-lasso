"""Closed one-case generated image custody control; no historical reader."""
import json
from pathlib import Path
import subprocess
import sys

EXPECTED_SCHEMA = 'service-lasso.reader-image-control.v1'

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
            and set(value) == {'schema','qualified','heldAndBound','negativeControls'}
            and value['schema'] == EXPECTED_SCHEMA and value['qualified'] is False
            and value['heldAndBound'] is True and type(value['negativeControls']) is int
            and value['negativeControls'] == 6):
        return {'schema':'service-lasso.reader-image-observation.v1','qualified':False,
                'outcome':'observed','processTreeExit':'verified','fixture':'retained'}
    return {'schema':'service-lasso.reader-image-observation.v1','qualified':False,
            'outcome':'unavailable','processTreeExit':'unverified','fixture':'runner-teardown'}

def main():
    try:
        result = subprocess.run([sys.executable, '-B', str(Path(__file__).with_name('test_windows_reader_image_native.py'))],
                                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                timeout=150, check=False)
        observed = receipt(result.returncode, result.stdout)
    except (OSError, subprocess.SubprocessError):
        observed = receipt(None, b'')
    print(json.dumps(observed, sort_keys=True))
    return 0 if observed['outcome'] == 'observed' else 1

if __name__ == '__main__': raise SystemExit(main())
