"""Pinned archive checks for the proposed SI-10 hosted fixture.

Preparation only: this module does not start a process, access the network, or
extract an archive. The calling fixture must use ordinary launcher acquisition.
"""
import hashlib
import io
import json
import tarfile
import zipfile
from pathlib import Path

PINS_SHA256 = 'f92ea38515d17d5fda429ef60820564e7bdb701e65eb360972b72a3ba331ca17'
MAX_ARCHIVE = 256 * 1024 * 1024
MAX_MEMBER = 128 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def pins(path):
    raw = Path(path).read_bytes()
    if digest(raw) != PINS_SHA256:
        raise ValueError('pins_mismatch')
    data = json.loads(raw)
    if data['qualified'] is not False or data['source'] != '226da3aee5042725c6b0a23f7a92ddd2159bf30d' or data['run'] != '52934067963':
        raise ValueError('pins_identity')
    return data


def checked_archive(raw, expected, images):
    if len(raw) > MAX_ARCHIVE or digest(raw) != expected:
        raise ValueError('archive_mismatch')
    found = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode='r:gz') as archive:
        for member in archive:
            # Verify members in memory; never extract or follow links.
            name = Path(member.name).name
            if name not in images:
                continue
            if name in found or not member.isfile() or member.size > MAX_MEMBER:
                raise ValueError('image_shape')
            stream = archive.extractfile(member)
            if stream is None:
                raise ValueError('image_unavailable')
            content = stream.read(MAX_MEMBER + 1)
            if len(content) != member.size or digest(content) != images[name]:
                raise ValueError('image_mismatch')
            found[name] = images[name]
    if found != images:
        raise ValueError('image_inventory')
    return found


def hosted_zip(raw, host):
    if len(raw) > MAX_ARCHIVE or 'sha256:' + digest(raw) != host['digest']:
        raise ValueError('artifact_mismatch')
    expected = host['core']['asset']
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        names = [item for item in archive.infolist() if item.filename == expected]
        if len(names) != 1 or names[0].is_dir() or names[0].file_size > MAX_ARCHIVE:
            raise ValueError('artifact_inventory')
        payload = archive.read(names[0])
    checked_archive(payload, host['core']['archive'], host['core']['images'])
    return payload
