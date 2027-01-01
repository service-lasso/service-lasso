"""Native generated Job hint lifecycle; missing notifications never fail as proof."""
import hashlib
from pathlib import Path
import subprocess
import sys

from windows_linker_events import attach
from windows_owned_job import OwnedJob
from windows_process_handles import Held

image=Path(sys.executable).resolve()
with image.open('rb') as stream:
    digest=hashlib.file_digest(stream,'sha256').hexdigest()
watchers=[]
def observe(job):
    if job.process is not None or job.active()!=0:
        raise ValueError('job was not inactive before observer attachment')
    watcher=attach(job,lambda _pid:None)
    watchers.append(watcher)
    return watcher
job=None;owner=None
try:
    job=OwnedJob([str(image),'-c','import sys;sys.stdin.buffer.read(1)'],before_spawn=observe,
                 before_resume=lambda pid:Held(pid,image,digest),stdin=subprocess.PIPE,
                 stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    owner=job.bound
    job.process.stdin.write(b'x');job.process.stdin.close()
    if job.process.wait(timeout=30)!=0: raise ValueError('fixture unavailable')
    watchers[0].close()
    job.wait_empty([owner],30)
    job.close();job=None
finally:
    if job is not None:
        try: job.abort([owner] if owner is not None else [])
        finally: job=None
    if owner is not None: owner.close()
    for watcher in watchers: watcher.close()
print('Native generated Job hint lifecycle passed')
