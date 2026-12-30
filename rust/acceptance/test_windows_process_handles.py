"""Native disposable process fixture controls; never an installed-product receipt."""
import hashlib
from pathlib import Path
import subprocess
import sys

from windows_process_handles import Held, child

image = Path(sys.executable).resolve()
with image.open("rb") as stream:
    digest = hashlib.file_digest(stream, "sha256").hexdigest()
program = r'''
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
owner = subprocess.Popen([sys.executable, "-u", "-c", program], stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
parent = worker = None
try:
    pid = int(owner.stdout.readline().strip())
    parent = Held(owner.pid, image, digest)
    try:
        child(parent, owner.pid, image, digest, terminate_access=True)
    except ValueError:
        pass
    else:
        raise AssertionError("accepted non-child")
    try:
        child(parent, pid, image, "0" * 64, terminate_access=True)
    except ValueError:
        pass
    else:
        raise AssertionError("accepted altered image pin")
    worker = child(parent, pid, image, digest, terminate_access=True)
    if worker.exited(0) or parent.exited(0):
        raise AssertionError("fixture exited early")
    worker.stop_child(parent)
    if not worker.exited(10000) or parent.exited(0):
        raise AssertionError("held child exit or parent continuity missing")
    try:
        worker.stop_child(parent)
    except ValueError:
        pass
    else:
        raise AssertionError("accepted a second termination")
finally:
    if owner.stdin:
        owner.stdin.close()
    try:
        owner.wait(timeout=15)
    finally:
        if worker:
            worker.close()
        if parent:
            parent.close()
if owner.returncode != 0:
    raise RuntimeError("owned fixture failed")
print("Native held-child identity and exit controls passed")
