"""Closed categories from the existing held-image identity query only."""
import argparse
import ctypes
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_image_ctor_detail as base
import windows_reader_msvc_stage as stage

SCHEMA = 'service-lasso.reader-image-identity.v1'
FIELDS = ('query', 'attributes', 'links', 'index', 'size')
VALUES = {'query': ('unavailable', 'succeeded', 'failed'),
          'attributes': ('unavailable', 'ordinary', 'disallowed'),
          'links': ('unavailable', 'one', 'other'),
          'index': ('unavailable', 'nonzero', 'zero'),
          'size': ('unavailable', 'within-limit', 'empty', 'over-limit')}

class Observer:
    def __init__(self): self.values = {name: 'unavailable' for name in FIELDS}
    def record(self, ok, ptr, info_type, limit):
        try:
            if not ok:
                self.values['query'] = 'failed'
                return
            row = ctypes.cast(ptr, ctypes.POINTER(info_type)).contents
            size = (row.size_high << 32) | row.size_low
            index = (row.index_high << 32) | row.index_low
            self.values.update(query='succeeded', attributes='disallowed' if row.attributes & 0x410 else 'ordinary',
                               links='one' if row.links == 1 else 'other', index='nonzero' if index else 'zero',
                               size='empty' if not size else 'within-limit' if size <= limit else 'over-limit')
        except BaseException:
            self.values = {name: 'unavailable' for name in FIELDS}


def run(record, path, factory, module, machine):
    observer = Observer()
    original_identity = module.HeldImage._identity
    def identity(image):
        original_query = module.kernel.GetFileInformationByHandle
        def query(handle, ptr):
            result = original_query(handle, ptr)
            observer.record(result, ptr, module.Info, module.MAX_IMAGE)
            return result
        module.kernel.GetFileInformationByHandle = query
        try: return original_identity(image)
        finally: module.kernel.GetFileInformationByHandle = original_query
    module.HeldImage._identity = identity
    try: result = base.run(record, path, factory, module, machine)
    finally: module.HeldImage._identity = original_identity
    result['schema'] = SCHEMA; result['identityDetail'] = observer.values
    return result


def unavailable():
    result = base.unavailable(); result['schema'] = SCHEMA
    result['identityDetail'] = {name: 'unavailable' for name in FIELDS}
    return result


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()) or value.get('schema') != SCHEMA: return False
    fields = value['identityDetail']
    if type(fields) is not dict or set(fields) != set(FIELDS) or any(fields[key] not in VALUES[key] for key in FIELDS): return False
    if fields['query'] != 'succeeded' and any(fields[key] != 'unavailable' for key in FIELDS if key != 'query'): return False
    if fields['query'] == 'succeeded' and any(fields[key] == 'unavailable' for key in FIELDS if key != 'query'): return False
    original = {key: item for key, item in value.items() if key != 'identityDetail'}; original['schema'] = base.SCHEMA
    if not base.valid(original): return False
    if value['constructor']['identity'] == 'not-entered' and fields['query'] != 'unavailable': return False
    if value['constructor']['identity'] == 'returned' and fields != dict(query='succeeded', attributes='ordinary', links='one', index='nonzero', size='within-limit'): return False
    return True


def main():
    parser = argparse.ArgumentParser(); parser.add_argument('--receipt', required=True); parser.add_argument('--image', required=True)
    parser.add_argument('--child', action='store_true'); args = parser.parse_args()
    if args.child:
        try:
            raw = Path(args.receipt).read_bytes()
            if len(raw) > 4096: raise ValueError('receipt unavailable')
            record = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=base.detail.base.unique)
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
