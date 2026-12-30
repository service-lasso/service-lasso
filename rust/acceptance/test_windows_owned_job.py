"""Native disposable tree controls; never a product or installed receipt."""
import hashlib
from pathlib import Path
import subprocess
import sys

from windows_owned_job import OwnedJob
from windows_process_handles import Held, child

image = Path(sys.executable).resolve()
with image.open("rb") as stream:
    image_sha = hashlib.file_digest(stream, "sha256").hexdigest()
script = r'''
import subprocess, sys
child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(120)"])
print(child.pid, flush=True)
try:
    sys.stdin.read()
finally:
    if child.poll() is None:
        child.terminate()
    child.wait(timeout=10)
'''
job = OwnedJob([sys.executable, "-u", "-c", script], stdin=subprocess.PIPE,
               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
owner, parent, worker = job.process, None, None
try:
    pid = int(owner.stdout.readline().strip())
    parent = Held(owner.pid, image, image_sha)
    worker = child(parent, pid, image, image_sha, terminate_access=True)
    if job.active() != 2:
        raise AssertionError("job did not own both processes")
    try:
        job.wait_empty([parent, worker], .1)
    except ValueError:
        pass
    else:
        raise AssertionError("live tree accepted as exited")
    worker.stop_child(parent)
    if not worker.exited(10000) or parent.exited(0):
        raise AssertionError("child exit or parent continuity missing")
finally:
    owner.stdin.close()
    try:
        owner.wait(timeout=15)
        job.wait_empty([handle for handle in (parent, worker) if handle], 10)
        job.close()
    finally:
        if worker:
            worker.close()
        if parent:
            parent.close()
if owner.returncode != 0:
    raise RuntimeError("owned fixture failed")
print("Native suspended-start job and complete-tree exit controls passed")
