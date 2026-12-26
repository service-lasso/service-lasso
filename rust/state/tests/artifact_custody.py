"""Real shared/exclusive custody, stale profiles and late-child admission."""
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
if not __debug__ or len(sys.argv)!=2:raise SystemExit('assertions and fixture executable required')
fixture=Path(sys.argv[1]).resolve(strict=True);root=Path(tempfile.mkdtemp(prefix='artifact-lifetime-'));root.chmod(0o700)
env={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};env['PATH']=''
passed=False;children=[];count=0

def run(*args,ok=True,extra=None):
 p=subprocess.run([fixture,*args],env=dict(env,**(extra or {})),capture_output=True,timeout=10)
 assert (p.returncode==0)==ok,p.stderr[:128]
 return json.loads(p.stdout) if ok else None

def owner(mode,profile,effect):
 p=subprocess.Popen([fixture,mode,profile,effect],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE);children.append(p)
 q=queue.Queue();threading.Thread(target=lambda:q.put(p.stdout.readline(8192)),daemon=True).start();event=json.loads(q.get(timeout=10));return p,event

def close(p,kill=False):
 if p.poll() is None:
  if kill:p.kill()
  else:p.stdin.close()
 p.wait(timeout=10)
 if not p.stdin.closed:p.stdin.close()
 p.stdout.close();p.stderr.close()

def create(name):
 folder=root/name;folder.mkdir(mode=0o700);profile=folder/'profile.json';assert run('create',folder,profile)['created'];return folder,profile
try:
 assert run('env')==dict(held=False);count+=1
 for raw in ['{}','bad-json','x'*8193]:run('env',ok=False,extra={'SERVICE_LASSO_BUNDLE_CUSTODY':raw});count+=1
 folder,profile=create('held');marker=folder/'slot/.bundle-lifetime.json';original=marker.read_bytes();effect=folder/'effect'
 child,ready=owner('hold',profile,effect);assert ready['held'] and len(ready['tag'])==64 and effect.read_bytes()==b'guarded effect'
 run('retire',profile,effect,ok=False);assert marker.read_bytes()==original;close(child,kill=True)
 assert run('retire',profile,effect)==dict(retired=True);run('hold',profile,folder/'late-effect',ok=False);assert not (folder/'late-effect').exists();count+=1
 folder,profile=create('gap');effect=folder/'effect';child,ready=owner('gap',profile,effect);assert ready==dict(created=True)
 assert run('retire',profile,effect)==dict(retired=True);child.stdin.write(b'continue\n');child.stdin.flush();child.wait(timeout=10);assert child.returncode!=0 and not effect.exists();close(child);count+=1
 folder,profile=create('stale');data=json.loads(profile.read_text())
 for key,value in [('schemaVersion',2),('nonce','3'*64),('releaseFingerprint','4'*64),('directory',str(root/'absent'))]:
  changed=dict(data);changed[key]=value;bad=folder/('bad-'+key+'.json');bad.write_text(json.dumps(changed));effect=folder/('effect-'+key);run('hold',bad,effect,ok=False);assert not effect.exists();count+=1
 folder,profile=create('replaced');(folder/'slot').rename(folder/'retained-original');(folder/'slot').mkdir(mode=0o700);shutil.copyfile(folder/'retained-original/.bundle-lifetime.json',folder/'slot/.bundle-lifetime.json');effect=folder/'effect'
 run('hold',profile,effect,ok=False);assert not effect.exists();count+=1
 passed=True;print(json.dumps(dict(classification='generated-artifact-lifetime-only',cases=count,selectionAuthorized=False)))
finally:
 for child in children:
  if child.poll() is None:close(child,kill=True)
 if passed:shutil.rmtree(root)
 else:print('Retained controlled fixture',root,file=sys.stderr)
