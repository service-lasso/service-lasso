"""Bind a generated held-linker build receipt to its bounded native output."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
import windows_reader_lld_bound as bound
from windows_reader_image_policy import MAX_IMAGE

SCHEMA = 'service-lasso.reader-held-build-image.v1'
HEX = re.compile(r'[0-9a-f]{64}')


def unavailable():
    return {'schema': SCHEMA, 'qualified': False, 'sourceBinding': 'unverified',
            'outcome': 'unavailable', 'processTreeExit': 'unverified', 'imageSha256': None}


def admit(record, image_path, factory, machine):
    result = unavailable()
    if (not bound.valid(record) or record['outcome'] != 'built'
            or record['cleanup'] != 'observed' or record['waitResult'] != 'zero'
            or record['requestedLinker'] != 'held-copy'):
        return result
    held = None
    try:
        path = Path(image_path)
        if not path.is_absolute() or path.is_symlink(): return result
        with path.open('rb') as stream:
            data = stream.read(MAX_IMAGE + 1)
        if not 0 < len(data) <= MAX_IMAGE: return result
        digest = hashlib.sha256(data).hexdigest()
        held = factory(path, digest, machine)
        held.verify()
        held.close()
        held = None
        result.update(outcome='built', processTreeExit='verified', imageSha256=digest)
    except BaseException:
        return unavailable()
    finally:
        if held is not None:
            try: held.close()
            except BaseException: result = unavailable()
    return result


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result: raise ValueError('duplicate')
        result[key] = value
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--receipt', required=True)
    parser.add_argument('--image', required=True)
    args = parser.parse_args()
    result = unavailable()
    try:
        raw = Path(args.receipt).read_bytes()
        if len(raw) > 4096: raise ValueError('receipt unavailable')
        record = json.loads(raw.decode('utf-8-sig'), object_pairs_hook=unique)
        import platform
        from windows_reader_image import HeldImage
        result = admit(record, args.image, HeldImage, platform.machine())
    except (OSError, ValueError, UnicodeError):
        pass
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' else 1


if __name__ == '__main__': raise SystemExit(main())
