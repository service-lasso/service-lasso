"""Actual product archive custody, process death and foreign-file refusals."""
import hashlib
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
if not __debug__ or len(sys.argv)!=6:
    raise SystemExit('assertions, fixture, archive, release, source and version required')
fixture,archive,release_file=map(lambda p:Path(p).resolve(strict=True),sys.argv[1:4]);source,version=sys.argv[4:]
release=json.loads(release_file.read_text());assert release['sourceCommit']==source and release['version']==version
root=Path(tempfile.mkdtemp(prefix='native-bundle-staging-'));root.chmod(0o700)
env={k:v for k,v in os.environ.items() if k in ['SystemRoot','SYSTEMROOT','TEMP','TMP']};env['PATH']=''
passed=False;count=0

def args(folder,mode):return [fixture,release_file,archive,source,version,folder,mode]
def run(folder,mode,accepted=True):
    result=subprocess.run(args(folder,mode),env=env,capture_output=True,timeout=30)
    assert (result.returncode==0)==accepted,result.stderr[:128]
    if accepted:
        receipt=json.loads(result.stdout);assert receipt['files']==6 and not receipt['productionAdmission'] and not receipt['runtimeEffectsVerified']
    return result

def checkpoint(folder,phase):
    child=subprocess.Popen(args(folder,'checkpoint:'+phase),env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    q=queue.Queue();threading.Thread(target=lambda:q.put(child.stdout.readline(8192)),daemon=True).start()
    try:
        event=json.loads(q.get(timeout=20));assert event==dict(phase=phase)
    finally:
        if child.poll() is None:child.kill()
        child.wait(timeout=10)
        child.stdin.close();child.stdout.close();child.stderr.close()

def snapshot(folder):return (folder/'.service-lasso/native-state/state.json').read_bytes()
def incoming(folder):
    state=json.loads(snapshot(folder));nonce=state['documents']['core-bundle-incoming-v1']['nonce'];return folder/('.bundle-incoming-'+nonce)
def fresh(name):
    folder=root/name;folder.mkdir(mode=0o700);return folder

def verified(folder):
    cached=folder/('.bundle-'+release['sha256']+'.tar.gz')
    assert hashlib.sha256(cached.read_bytes()).hexdigest()==release['sha256']
    assert not list(folder.glob('.bundle-incoming-*'))
try:
    normal=fresh('normal');run(normal,'stage');verified(normal);before=snapshot(normal);run(normal,'recover');assert snapshot(normal)==before;count+=1
    for phase in ['Intent','Created','Identity','PartialCopied','Copied','Reserved','Published','Unlinked']:
        folder=fresh(phase);checkpoint(folder,phase)
        if phase in ['Created','Identity','PartialCopied']:
            file=incoming(folder);before=snapshot(folder);identity=file.stat().st_ino;run(folder,'recover',False);assert snapshot(folder)==before and file.exists() and file.stat().st_ino==identity
        else:
            run(folder,'recover');verified(folder)
        count+=1
    for phase,replace in [('Identity','incoming'),('Reserved','destination'),('Published','destination')]:
        folder=fresh('foreign-'+phase);checkpoint(folder,phase)
        target=incoming(folder) if replace=='incoming' else folder/('.bundle-'+release['sha256']+'.tar.gz')
        if target.exists():target.rename(folder/'retained-original')
        target.write_bytes(b'foreign-owned-data');before=snapshot(folder);identity=target.stat().st_ino
        run(folder,'recover',False);assert snapshot(folder)==before and target.read_bytes()==b'foreign-owned-data' and target.stat().st_ino==identity;count+=1
    corrupt=fresh('corrupt');run(corrupt,'stage');target=corrupt/('.bundle-'+release['sha256']+'.tar.gz')
    with target.open('r+b') as file:byte=file.read(1);file.seek(0);file.write(bytes([byte[0]^1]))
    before=snapshot(corrupt);changed=hashlib.sha256(target.read_bytes()).hexdigest();run(corrupt,'recover',False);assert snapshot(corrupt)==before and hashlib.sha256(target.read_bytes()).hexdigest()==changed;count+=1
    for phase in ['Identity','PartialCopied','Copied','Published']:
        folder=fresh('same-inode-'+phase);checkpoint(folder,phase);target=incoming(folder);identity=target.stat().st_ino
        with target.open('r+b') as file:
            byte=file.read(1);file.seek(0);file.write(bytes([byte[0]^1]) if byte else b'unknown-same-identity')
        before=snapshot(folder);changed=hashlib.sha256(target.read_bytes()).hexdigest()
        run(folder,'recover',False);assert snapshot(folder)==before and target.exists() and target.stat().st_ino==identity and hashlib.sha256(target.read_bytes()).hexdigest()==changed;count+=1
    malformed=fresh('malformed-owned');checkpoint(malformed,'Copied')
    changed=subprocess.run(args(malformed,'corrupt-owned'),env=env,capture_output=True,timeout=20);assert changed.returncode==0
    file=incoming(malformed);before=snapshot(malformed);identity=file.stat().st_ino
    run(malformed,'recover',False);assert snapshot(malformed)==before and file.exists() and file.stat().st_ino==identity;count+=1
    conflict=fresh('conflicting-reservation');checkpoint(conflict,'Copied')
    changed=subprocess.run(args(conflict,'conflict-owned'),env=env,capture_output=True,timeout=20);assert changed.returncode==0
    file=incoming(conflict);before=snapshot(conflict);identity=file.stat().st_ino
    run(conflict,'recover',False);assert snapshot(conflict)==before and file.exists() and file.stat().st_ino==identity;count+=1
    passed=True
    print(json.dumps(dict(classification='generated-product-archive-custody-and-interruption',sourceRevision=source,version=version,cases=count,productionAdmission=False,runtimeEffectsVerified=False)))
finally:
    if passed:shutil.rmtree(root)
    else:print('Retained controlled fixture',root,file=sys.stderr)
