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

# A short-lived command must be bound before it can execute. Keep a second
# observed handle on negative paths so cleanup is proved through actual exit.
from unittest.mock import patch
import windows_owned_build
import windows_owned_job

for _ in range(5):
    if windows_owned_build.run([str(image), '-c', 'pass'], cwd=str(image.parent), env=dict(__import__('os').environ), timeout=30) != b'':
        raise AssertionError('unexpected short-lived output')

observers = []
def fail_binding(pid):
    observers.append(Held(pid, image, image_sha))
    raise ValueError('generated bind refusal')
try:
    OwnedJob([str(image), '-c', 'pass'], before_resume=fail_binding, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
except ValueError:
    if len(observers) != 1 or not observers[0].exited(10000):
        raise AssertionError('bind failure did not dispose owned process')
else:
    raise AssertionError('bind failure accepted')
finally:
    for observed in observers: observed.close()

observers = []
bound = []
def bind_before_resume(pid):
    observers.append(Held(pid, image, image_sha))
    bound.append(Held(pid, image, image_sha))
    return bound[-1]
try:
    with patch.object(windows_owned_job, 'resume', return_value=0xffffffff):
        OwnedJob([str(image), '-c', 'pass'], before_resume=bind_before_resume, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
except ValueError:
    if len(observers) != 1 or not observers[0].exited(10000) or len(bound) != 1 or bound[0].handle is not None:
        raise AssertionError('resume failure did not dispose held process')
else:
    raise AssertionError('resume failure accepted')
finally:
    for observed in observers: observed.close()
print('Native pre-resume identity and failure cleanup controls passed')

# Force a constructor failure only after the resumed root has created a real
# child. The constructor must drain the assigned Job before releasing custody.
import os
import threading
from windows_owned_members import member

read_fd,write_fd=os.pipe()
reader=os.fdopen(read_fd,'rb',buffering=0)
writer=os.fdopen(write_fd,'wb',buffering=0)
ready=threading.Event();observed={};failure={'resumed':False,'injected':False,'drained':False}
real_resume=windows_owned_job.resume
real_close=windows_owned_job.close
real_wait=OwnedJob.wait_empty
class Observer:
    def close(self): pass

def read_child():
    observed['line']=reader.readline()
    ready.set()
thread=threading.Thread(target=read_child,daemon=True);thread.start()
def before_spawn(raw):
    observed['job']=raw
    return Observer()
def before_resume(pid):
    observed['root']=Held(pid,image,image_sha)
    return Held(pid,image,image_sha)
def resume_then_mark(handle):
    result=real_resume(handle)
    failure['resumed']=True
    return result
def fail_thread_close(handle):
    result=real_close(handle)
    if failure['resumed'] and not failure['injected']:
        failure['injected']=True
        if not ready.wait(15): raise AssertionError('child fixture unavailable')
        observed['child']=Held(int(observed['line']),image,image_sha)
        if not member(observed['child'].handle,observed['job']):
            raise AssertionError('child Job membership unavailable')
        return False
    return result
def verify_empty(raw,handles,timeout):
    result=real_wait(raw,handles,timeout)
    if raw.active()!=0: raise AssertionError('owned Job not empty')
    failure['drained']=True
    return result
script='import subprocess,sys,time; p=subprocess.Popen([sys.executable,"-c","import time;time.sleep(120)"]); print(p.pid,flush=True); time.sleep(120)'
try:
    with patch.object(windows_owned_job,'resume',side_effect=resume_then_mark), \
         patch.object(windows_owned_job,'close',side_effect=fail_thread_close), \
         patch.object(OwnedJob,'wait_empty',verify_empty):
        try:
            OwnedJob([str(image),'-u','-c',script],before_spawn=before_spawn,before_resume=before_resume,
                     stdin=subprocess.DEVNULL,stdout=writer,stderr=subprocess.DEVNULL)
        except OSError:
            pass
        else:
            raise AssertionError('post-resume failure accepted')
    if (not failure['injected'] or not failure['drained'] or
            not observed['root'].exited(10000) or not observed['child'].exited(10000)):
        raise AssertionError('post-resume owned exits unavailable')
finally:
    writer.close()
    thread.join(10)
    if not thread.is_alive(): reader.close()
    for key in ('root','child'):
        if key in observed: observed[key].close()
    if thread.is_alive(): raise RuntimeError('fixture pipe did not close')
print('Native post-resume failure drained owned tree')
