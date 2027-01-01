"""Compare generated fixture snapshots without equating different object IDs."""
import re

HEX = re.compile(r'^[0-9a-f]{64}$')

def normalize(snapshot):
    if type(snapshot) is not dict or not 1 <= len(snapshot) <= 10000 or '.' not in snapshot:
        raise ValueError('fixture comparison unavailable')
    result = {}
    for name, row in snapshot.items():
        if (type(name) is not str or not name or (name != '.' and
                (name.startswith('/') or any(part in ('', '.', '..') for part in name.split('/'))))
                or type(row) not in (tuple, list) or len(row) != 4):
            raise ValueError('fixture comparison unavailable')
        kind, identity, security, digest = row
        if (kind not in ('file','directory') or type(identity) not in (tuple,list) or len(identity) != 9
                or any(type(value) is not int or value < 0 for value in identity)
                or type(security) is not str or not HEX.fullmatch(security)):
            raise ValueError('fixture comparison unavailable')
        if ((kind == 'directory' and digest is not None) or
                (kind == 'file' and (type(digest) is not str or not HEX.fullmatch(digest)))):
            raise ValueError('fixture comparison unavailable')
        volume, high, low, attrs, links, size_high, size_low, _, _ = identity
        if (not (high or low) or attrs & 0x400 or bool(attrs & 0x10) != (kind == 'directory')
                or (kind == 'file' and links != 1)):
            raise ValueError('fixture comparison unavailable')
        result[name] = (kind, attrs, links, size_high, size_low, security, digest)
    if result['.'][0] != 'directory': raise ValueError('fixture comparison unavailable')
    return result

def equal(current, prior):
    return normalize(current) == normalize(prior)
