"""Generated image custody controls; never launches a historical reader."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time

from windows_reader_image import HeldImage
from windows_reader_image_policy import MAX_IMAGE
from windows_reader_job import OwnedJob, remaining
from windows_snapshot import INVALID, kernel

if os.name != 'nt': raise SystemExit('Windows native host required')
source = Path(sys.executable).resolve(strict=True)
with source.open('rb') as current:
    data = current.read(MAX_IMAGE + 1)
if not 0 < len(data) <= MAX_IMAGE: raise ValueError('source image unavailable')
digest = hashlib.sha256(data).hexdigest()
machine = platform.machine().lower()
if machine not in ('amd64','x86_64','arm64','aarch64'): raise ValueError('host unavailable')
wrong = 'arm64' if machine in ('amd64','x86_64') else 'amd64'
root = Path(tempfile.mkdtemp(prefix='rl5-image-control-')).resolve()
image = root / 'fixture.exe'
with image.open('xb') as output:
    output.write(data); output.flush(); os.fsync(output.fileno())

def refused(fn):
    try: fn()
    except ValueError: return
    raise ValueError('expected refusal unavailable')

refused(lambda: HeldImage(image, '0'*64, machine))
refused(lambda: HeldImage(image, digest, wrong))
linked = root / 'linked.exe'
os.link(image, linked)
refused(lambda: HeldImage(image, digest, machine))
linked.unlink()
writer = kernel.CreateFileW(str(image), 0x40000000, 7, None, 3, 0x00200000, None)
if not writer or writer == INVALID: raise ValueError('writer control unavailable')
try:
    refused(lambda: HeldImage(image, digest, machine))
finally:
    if not kernel.CloseHandle(writer): raise ValueError('writer close unavailable')

held = HeldImage(image, digest, machine)
job = None
observed = False
try:
    denied = kernel.CreateFileW(str(image), 0x40000000, 7, None, 3, 0x00200000, None)
    if denied and denied != INVALID:
        kernel.CloseHandle(denied)
        raise ValueError('image writer admitted')
    try:
        os.replace(image, root / 'renamed.exe')
    except OSError:
        pass
    else:
        raise ValueError('image rename admitted')
    held.verify()
    env = {key:os.environ[key] for key in ('SystemRoot','PATH','TEMP','TMP') if key in os.environ}
    env['PYTHONHOME'] = sys.base_prefix
    job = OwnedJob([str(image), '-c', 'pass'], before_resume=held.bind_process,
                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)
    deadline = time.monotonic() + 20
    if job.process.wait(timeout=remaining(deadline)) != 0: raise ValueError('generated process unavailable')
    job.wait_empty_until([job.bound], deadline)
    held.verify()
    job.close()
    job.bound.close(); job = None
    remaining(deadline)
    observed = True
finally:
    if job is not None:
        try: job.abort([job.bound] if job.bound is not None else [])
        finally:
            if job.bound is not None: job.bound.close()
    held.close()
    if observed: remaining(deadline)
print(json.dumps({'schema':'service-lasso.reader-image-control.v1','qualified':False,
                  'heldAndBound':True,'negativeControls':6}))
