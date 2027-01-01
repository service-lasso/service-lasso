"""Fixed stage observations around existing held build-image admission."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_held_build_image as base
import windows_reader_msvc_stage as stage

SCHEMA = 'service-lasso.reader-image-detail.v1'
STATES = ('not-entered', 'entered', 'returned', 'raised')
SIZES = ('unavailable', 'empty', 'within-limit', 'over-limit')

class Observer:
    def __init__(self):
        self.states = {name: 'not-entered' for name in ('read', 'hold', 'verify', 'close')}
        self.size = 'unavailable'
    def wrap(self, name, original):
        def call(*args, **kwargs):
            previous = self.states[name]
            if previous != 'raised': self.states[name] = 'entered'
            try: value = original(*args, **kwargs)
            except BaseException:
                self.states[name] = 'raised'
                raise
            if previous != 'raised': self.states[name] = 'returned'
            return value
        return call

class ReadStream:
    def __init__(self, stream, observer): self.stream, self.observer = stream, observer
    def __enter__(self):
        try: self.stream.__enter__()
        except BaseException:
            self.observer.states['read'] = 'raised'
            raise
        return self
    def read(self, count):
        try: data = self.stream.read(count)
        except BaseException:
            self.observer.states['read'] = 'raised'
            raise
        self.observer.size = 'empty' if len(data) == 0 else 'within-limit' if len(data) <= base.MAX_IMAGE else 'over-limit'
        return data
    def __exit__(self, *args):
        try: result = self.stream.__exit__(*args)
        except BaseException:
            self.observer.states['read'] = 'raised'
            raise
        self.observer.states['read'] = 'returned' if args[0] is None else 'raised'
        return result

class Held:
    def __init__(self, target, observer): self.target, self.observer = target, observer
    def verify(self): return self.observer.wrap('verify', self.target.verify)()
    def close(self): return self.observer.wrap('close', self.target.close)()


def run(record, path, factory, machine):
    observer = Observer()
    old_open = Path.open
    def open_observed(target, *args, **kwargs):
        observer.states['read'] = 'entered'
        try: stream = old_open(target, *args, **kwargs)
        except BaseException:
            observer.states['read'] = 'raised'
            raise
        return ReadStream(stream, observer)
    def held(*args):
        target = observer.wrap('hold', factory)(*args)
        return Held(target, observer)
    Path.open = open_observed
    try: result = base.admit(record, path, held, machine)
    finally: Path.open = old_open
    return {'schema': SCHEMA, 'qualified': False, 'outcome': result['outcome'],
            'stage': observer.states, 'bytesClass': observer.size}


def unavailable():
    return {'schema': SCHEMA, 'qualified': False, 'outcome': 'unavailable',
            'stage': {name: 'not-entered' for name in ('read', 'hold', 'verify', 'close')},
            'bytesClass': 'unavailable'}


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()) or value['schema'] != SCHEMA or value['qualified'] is not False:
        return False
    if value['outcome'] not in ('built', 'unavailable') or value['bytesClass'] not in SIZES: return False
    stages = value['stage']
    if type(stages) is not dict or set(stages) != set(unavailable()['stage']) or any(stage not in STATES for stage in stages.values()): return False
    if any(status == 'entered' for status in stages.values()): return False
    if stages['read'] != 'returned' and stages['hold'] != 'not-entered': return False
    if stages['hold'] != 'returned' and (stages['verify'] != 'not-entered' or stages['close'] != 'not-entered'): return False
    if stages['read'] == 'returned' and value['bytesClass'] == 'unavailable': return False
    if value['bytesClass'] in ('empty', 'over-limit') and stages['hold'] != 'not-entered': return False
    if value['outcome'] == 'built':
        return value['bytesClass'] == 'within-limit' and all(stage == 'returned' for stage in stages.values())
    return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--receipt', required=True); parser.add_argument('--image', required=True)
    parser.add_argument('--child', action='store_true'); args = parser.parse_args()
    if args.child:
        try:
            raw = Path(args.receipt).read_bytes()
            if len(raw) > 4096: raise ValueError('receipt unavailable')
            record = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=base.unique)
            import platform
            from windows_reader_image import HeldImage
            result = run(record, args.image, HeldImage, platform.machine())
        except BaseException: result = unavailable()
        print(json.dumps(result, sort_keys=True))
        return 0 if result['outcome'] == 'built' else 1
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child', '--receipt', args.receipt, '--image', args.image]
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=60, check=False)
        result = json.loads(child.stdout, object_pairs_hook=stage.control.cargo_observation.unique) if len(child.stdout) <= 4096 else None
        if not valid(result) or (child.returncode == 0) != (result['outcome'] == 'built'): result = None
    except (OSError, ValueError, subprocess.SubprocessError): result = None
    if result is None: result = unavailable()
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' else 1

if __name__ == '__main__': raise SystemExit(main())
