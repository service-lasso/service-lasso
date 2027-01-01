"""Closed inventory of generated, unpublished native archives."""
import hashlib
import io
import tarfile

CORE = frozenset(('service-lasso', 'lasso-api', 'lasso-gateway',
                  'lasso-process-custodian', 'core-components.json', 'core-provenance.json'))
TUI = frozenset(('service-lasso-tui', 'service-lasso-tui-rs'))
MAX_ARCHIVE = 512 * 1024 * 1024
MAX_MEMBER = 256 * 1024 * 1024
MAX_TOTAL = 384 * 1024 * 1024


def inspect(raw, expected):
    if len(raw) > MAX_ARCHIVE or expected not in (CORE, TUI):
        raise ValueError('inventory unavailable')
    members = {}
    total = 0
    with tarfile.open(fileobj=io.BytesIO(raw), mode='r:gz') as archive:
        for item in archive:
            if (item.name not in expected or item.name in members or not item.isfile()
                    or item.size > MAX_MEMBER or item.size < 1):
                raise ValueError('inventory unavailable')
            total += item.size
            if total > MAX_TOTAL:
                raise ValueError('inventory unavailable')
            stream = archive.extractfile(item)
            if stream is None:
                raise ValueError('inventory unavailable')
            data = stream.read(MAX_MEMBER + 1)
            if len(data) != item.size:
                raise ValueError('inventory unavailable')
            if item.name not in ('core-components.json', 'core-provenance.json'):
                if (len(data) < 64 or data[:6] != b'\x7fELF\x02\x01' or
                        int.from_bytes(data[18:20], 'little') != 183):
                    raise ValueError('native image unavailable')
            members[item.name] = data
    if set(members) != expected:
        raise ValueError('inventory unavailable')
    return members


def hashes(raw, members):
    return {'archive': hashlib.sha256(raw).hexdigest(),
            'members': {name: hashlib.sha256(data).hexdigest()
                        for name, data in sorted(members.items())}}
