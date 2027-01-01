"""Closed checks on a fresh generated cache, for reviewed SI-10 only."""
import hashlib
import json
from pathlib import Path

from artifacts import checked_archive


def _sha(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def capture(home, target, host):
    roots = list(Path(home).glob('.lasso-cache-*'))
    if len(roots) != 1 or roots[0].is_symlink() or not roots[0].is_dir():
        raise ValueError('fresh_cache_unavailable')
    root = roots[0]
    contents = {}
    for role in ('cli', 'tui'):
        records = list(root.glob(role + '-*.manifest'))
        if len(records) != 1 or records[0].is_symlink():
            raise ValueError('cache_manifest_unavailable')
        manifest_path = records[0]
        archive_path = manifest_path.with_suffix('.archive')
        if archive_path.is_symlink() or not archive_path.is_file():
            raise ValueError('cache_archive_unavailable')
        manifest = json.loads(manifest_path.read_bytes())
        selection = json.loads(manifest['selection'])
        inventory = json.loads(manifest['inventory'])
        expected = host[role]
        command = 'service-lasso-tui-rs' if role == 'tui' else 'service-lassoctl'
        if (manifest['schema'] != 1 or manifest['command'] != command or
                selection['service_id'] != '@' + role or
                selection['platform_key'] != target or
                selection['version'] != expected['version'] or
                selection['asset_name'] != expected['asset'] or
                selection['sha256'] != expected['archive'] or
                manifest['size'] != archive_path.stat().st_size or
                any(inventory.get(name) != digest for name, digest in expected['images'].items())):
            raise ValueError('cache_identity_mismatch')
        checked_archive(archive_path.read_bytes(), expected['archive'], expected['images'])
        # Values are compared internally only; receipt emits no paths or names.
        contents[role] = (_sha(manifest_path), _sha(archive_path),
                          manifest_path.stat().st_ino, archive_path.stat().st_ino)
    return (root.stat().st_dev, root.stat().st_ino, contents)
