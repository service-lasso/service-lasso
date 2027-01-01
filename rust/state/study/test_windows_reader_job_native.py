"""Generated Job-only controls. Never launches a historical reader."""
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

from windows_reader_handles import Held, child
from windows_reader_job import OwnedJob, remaining
from windows_reader_cleanup import settle

if os.name != 'nt':
    raise SystemExit('Windows native host required')
image = Path(sys.executable).resolve(strict=True)
with image.open('rb') as source:
    image_sha = hashlib.file_digest(source, 'sha256').hexdigest()

def bind(pid):
    return Held(pid, image, image_sha)

child_code = 'import time; time.sleep(120)'
root_code = '''import subprocess,sys,time
child=subprocess.Popen([sys.executable,'-c',sys.argv[1]],stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
print(child.pid,flush=True)
time.sleep(120)
'''

def line(stream):
    result = queue.Queue()
    threading.Thread(target=lambda: result.put(stream.readline(4096)), daemon=True).start()
    value = result.get(timeout=20)
    if not value or len(value) >= 4096: raise ValueError('control output unavailable')
    return value

def supervisor():
    job = None
    try:
        job = OwnedJob([str(image), '-u', '-c', root_code, child_code], before_resume=bind,
                       stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        root = job.process
        worker_pid = int(line(root.stdout).strip())
        if job.active() != 2: raise ValueError('control tree unavailable')
        print(json.dumps({'root':root.pid,'worker':worker_pid}), flush=True)
        time.sleep(120)
    finally:
        if job is not None:
            job.abort([job.bound])
            job.bound.close()

if len(sys.argv) == 2 and sys.argv[1] == '--supervisor':
    supervisor()
    raise SystemExit(1)
if len(sys.argv) != 1: raise SystemExit('invalid generated control')

started = time.monotonic()
supervisor_job = OwnedJob([str(image), '-u', str(Path(__file__).resolve()), '--supervisor'],
                          before_resume=bind, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
supervisor_proc = supervisor_job.process
supervisor_handle = supervisor_job.bound
root_handle = worker_handle = None
observed = False
try:
    ready = json.loads(line(supervisor_proc.stdout))
    if not isinstance(ready, dict) or set(ready) != {'root','worker'}: raise ValueError('control output unavailable')
    root_handle = child(supervisor_handle, ready['root'], image, image_sha)
    worker_handle = child(root_handle, ready['worker'], image, image_sha)
    if supervisor_handle.exited(0) or root_handle.exited(0) or worker_handle.exited(0):
        raise ValueError('control tree unavailable')
    if time.monotonic() - started > 30:
        raise ValueError('control startup deadline')
    supervisor_proc.kill()
    deadline = time.monotonic() + 15
    supervisor_proc.wait(timeout=remaining(deadline))
    for held in (supervisor_handle, root_handle, worker_handle):
        timeout_ms = max(1, int(remaining(deadline) * 1000))
        if not held.exited(timeout_ms): raise ValueError('control tree exit unavailable')
    supervisor_job.wait_empty_until([supervisor_handle, root_handle, worker_handle], deadline)
    remaining(deadline)
    observed = True
finally:
    settle(supervisor_job, [supervisor_handle, root_handle, worker_handle],
           (lambda: remaining(deadline)) if observed else None)
print(json.dumps({'schema':'service-lasso.reader-job-control.v1', 'qualified':False,
                  'controllerDeathTreeExit':True}))
