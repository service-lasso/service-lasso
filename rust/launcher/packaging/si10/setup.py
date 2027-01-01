"""Generated-only setup for the proposed SI-10 proof, not yet reviewed."""
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import zipfile

from artifacts import hosted_zip

REVISION = '226da3aee5042725c6b0a23f7a92ddd2159bf30d'


def _new_file(path, data, mode):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, mode)
    with os.fdopen(fd, 'wb') as output:
        output.write(data)
    os.chmod(path, mode)


def _zip_member(archive, name, limit):
    found = [info for info in archive.infolist() if info.filename == name]
    if len(found) != 1 or found[0].is_dir() or found[0].file_size > limit:
        raise ValueError('package_member')
    return archive.read(found[0])


def prepare(source, fixture, root, zip_bytes, host, target, build_record):
    source, root, fixture = Path(source), Path(root), Path(fixture)
    rev = subprocess.run(['git', '-C', str(source), 'rev-parse', 'HEAD'], check=True,
                         capture_output=True, text=True, timeout=10).stdout.strip()
    status = subprocess.run(['git', '-C', str(source), 'status', '--porcelain', '--untracked-files=all'],
                            check=True, capture_output=True, text=True, timeout=10).stdout
    native = {'linux-x64': 'x86_64', 'linux-arm64': 'aarch64'}
    if rev != REVISION or status or platform.machine() != native[target]:
        raise ValueError('source_or_host_mismatch')
    triple = {'linux-x64':'x86_64-unknown-linux-gnu', 'linux-arm64':'aarch64-unknown-linux-gnu'}[target]
    expected_fixture = Path(os.environ['RUNNER_TEMP'])/'si10-fixture-target'/triple/'release/lasso-process-fixture'
    if fixture != expected_fixture or fixture.is_symlink() or not fixture.is_file():
        raise ValueError('fixture_unavailable')
    with fixture.open('rb') as built:
        built_digest = hashlib.file_digest(built, 'sha256').hexdigest()
    if build_record != {'source':REVISION, 'target':target, 'fixtureSha256':built_digest, 'build':'locked-source-release'}:
        raise ValueError('fixture_build_binding')
    raw = hosted_zip(zip_bytes, host)
    package = root / 'package'
    package.mkdir(mode=0o700)
    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as archive:
        candidate = _zip_member(archive, 'candidate.json', 65536)
        sums = _zip_member(archive, 'SHA256SUMS.txt', 65536)
    _new_file(package / host['core']['asset'], raw, 0o600)
    _new_file(package / 'candidate.json', candidate, 0o600)
    _new_file(package / 'SHA256SUMS.txt', sums, 0o600)
    meta = json.loads(candidate)
    if meta['archive'] != host['core']['asset']:
        raise ValueError('candidate_asset')
    spec = importlib.util.spec_from_file_location('qualify_si10', source/'rust/launcher/packaging/qualify.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    held = module.verify(package, host['core']['version'], REVISION, target, host['core']['archive'])
    home = root / 'home'
    home.mkdir(mode=0o700)
    (home/'tmp').mkdir(mode=0o700)
    for name, (content, mode) in held.items():
        _new_file(home/name, content, mode)
    for role in ('@cli', '@tui'):
        destination = home/'services'/role
        destination.mkdir(mode=0o700, parents=True)
        shutil.copyfile(source/'services'/role/'service.json', destination/'service.json')
    demo = home/'services/demo'
    demo.mkdir(mode=0o700)
    _new_file(demo/'service.json', json.dumps({'id':'demo', 'name':'SI10 Demo',
                                               'executable':str(fixture), 'args':['sleep']}).encode(), 0o600)
    return home
