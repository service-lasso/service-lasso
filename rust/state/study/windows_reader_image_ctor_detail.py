"""Fixed observations around the unchanged native HeldImage constructor."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import windows_reader_image_detail as detail
import windows_reader_msvc_stage as stage

SCHEMA = 'service-lasso.reader-image-constructor.v1'
NAMES = ('chain', 'nativeOpen', 'identity', 'namedIdentity', 'namedMatch', 'validation')
STATES = ('not-entered', 'returned', 'raised')

class Observer:
    def __init__(self): self.values = {name: 'not-entered' for name in NAMES}
    def call(self, name, original, *args, **kwargs):
        try: result = original(*args, **kwargs)
        except BaseException:
            self.values[name] = 'raised'
            raise
        if self.values[name] != 'raised': self.values[name] = 'returned'
        return result


def factory_with_observer(factory, module, observer):
    def factory_call(path, digest, machine):
        target = os.path.normcase(os.path.abspath(str(path)))
        old = (module.HeldChain, module.kernel.CreateFileW, module.HeldImage._identity,
               module._native_named_identity, module._same_python_identity, module.validate)
        def chain(*a, **kw): return observer.call('chain', old[0], *a, **kw)
        def native_open(*a, **kw):
            if a and os.path.normcase(os.path.abspath(str(a[0]))) == target:
                return observer.call('nativeOpen', old[1], *a, **kw)
            return old[1](*a, **kw)
        def identity(*a, **kw): return observer.call('identity', old[2], *a, **kw)
        def named(*a, **kw): return observer.call('namedIdentity', old[3], *a, **kw)
        def matched(*a, **kw): return observer.call('namedMatch', old[4], *a, **kw)
        def validate(*a, **kw): return observer.call('validation', old[5], *a, **kw)
        try:
            module.HeldChain = chain; module.kernel.CreateFileW = native_open
            module.HeldImage._identity = identity; module._native_named_identity = named
            module._same_python_identity = matched; module.validate = validate
            return factory(path, digest, machine)
        finally:
            (module.HeldChain, module.kernel.CreateFileW, module.HeldImage._identity,
             module._native_named_identity, module._same_python_identity, module.validate) = old
    return factory_call


def run(record, path, factory, module, machine):
    observer = Observer()
    result = detail.run(record, path, factory_with_observer(factory, module, observer), machine)
    result['schema'] = SCHEMA
    result['constructor'] = observer.values
    return result


def unavailable():
    result = detail.unavailable(); result['schema'] = SCHEMA
    result['constructor'] = {name: 'not-entered' for name in NAMES}
    return result


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()) or value.get('schema') != SCHEMA: return False
    constructor = value['constructor']
    if type(constructor) is not dict or set(constructor) != set(NAMES) or any(state not in STATES for state in constructor.values()): return False
    original = {key: item for key, item in value.items() if key != 'constructor'}
    original['schema'] = detail.SCHEMA
    if not detail.valid(original): return False
    if value['stage']['hold'] == 'not-entered' and any(state != 'not-entered' for state in constructor.values()): return False
    if value['outcome'] == 'built' and any(state != 'returned' for state in constructor.values()): return False
    return True


def main():
    parser = argparse.ArgumentParser(); parser.add_argument('--receipt', required=True); parser.add_argument('--image', required=True)
    parser.add_argument('--child', action='store_true'); args = parser.parse_args()
    if args.child:
        try:
            raw = Path(args.receipt).read_bytes()
            if len(raw) > 4096: raise ValueError('receipt unavailable')
            record = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=detail.base.unique)
            import platform
            import windows_reader_image as module
            result = run(record, args.image, module.HeldImage, module, platform.machine())
        except BaseException: result = unavailable()
        print(json.dumps(result, sort_keys=True)); return 0 if result['outcome'] == 'built' else 1
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child', '--receipt', args.receipt, '--image', args.image]
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=60, check=False)
        result = json.loads(child.stdout, object_pairs_hook=stage.control.cargo_observation.unique) if len(child.stdout) <= 4096 else None
        if not valid(result) or (child.returncode == 0) != (result['outcome'] == 'built'): result = None
    except (OSError, ValueError, subprocess.SubprocessError): result = None
    if result is None: result = unavailable()
    print(json.dumps(result, sort_keys=True)); return 0 if result['outcome'] == 'built' else 1

if __name__ == '__main__': raise SystemExit(main())
