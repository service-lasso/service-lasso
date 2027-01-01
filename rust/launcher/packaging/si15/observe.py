"""Closed SI-15 first-owner diagnostic; generated fixture only."""
import argparse
import errno
import hashlib
import json
import os
import re
import signal
import stat
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parent.parent/'si10'
sys.path.insert(0, str(ROOT))
import artifacts
import containment
import context
import network
import setup

TREE = 'a7c46e5ab81edde3d30034133317b30e0985fb914086b64a3749c1bf0931bf9f'
STAGES = {'controller-libc','owner-ancestor','owner-exit','owner-stderr','initialization','spawn','owner-ready','service-start','worker-tree','lifecycle',
          'context','custody-owner','custody-gateway','custody-worker','custody-custodian',
          'custody-service','primary','cleanup','reap'}
CATEGORIES = {'none','EPERM','EACCES','ENOENT','EEXIST','EINVAL','ENOSPC','timeout',
              'owner-context','owner-tree','service-identity','custody-incomplete',
              'identity-exited','image-changed','context-changed','tree-changed',
              'tree-context','tree-observation-incomplete','exit-unverified','launcher-refused','glibc-version-missing',
              'readiness-timeout','readiness-frame','origin-invalid','other'}
LABELS = {'owner_context':'owner-context','owner_tree':'owner-tree',
          'service_identity':'service-identity','owner_custody_incomplete':'custody-incomplete',
          'owner_identity_exited':'identity-exited','owner_image_changed':'image-changed',
          'owner_context_changed':'context-changed','owner_tree_changed':'tree-changed',
          'owner_tree_context':'tree-context','observed_owner_exit_unverified':'exit-unverified',
          'initialization_refused':'launcher-refused', 'glibc_version_missing':'glibc-version-missing',
          'readiness timeout':'readiness-timeout', 'readiness frame':'readiness-frame',
          'local listener':'origin-invalid'}
ERRNOS = {errno.EPERM:'EPERM', errno.EACCES:'EACCES', errno.ENOENT:'ENOENT',
          errno.EEXIST:'EEXIST', errno.EINVAL:'EINVAL', errno.ENOSPC:'ENOSPC'}
MAX = 8192


def category(error):
    if isinstance(error, (TimeoutError, subprocess.TimeoutExpired)):
        return 'timeout'
    if isinstance(error, OSError):
        return ERRNOS.get(error.errno, 'other')
    if isinstance(error, ValueError):
        return LABELS.get(str(error), 'other')
    return 'other'


def cleanup_category(error, complete_tree):
    if (not complete_tree and isinstance(error,ValueError) and
            str(error)=='owner_tree_changed'):
        return 'tree-observation-incomplete'
    return category(error)


def validate_events(raw):
    if len(raw) > MAX: raise ValueError('events unavailable')
    result=[]
    for line in raw.splitlines():
        row=json.loads(line)
        stage = row.get('stage') if isinstance(row,dict) else None
        expected = ({'stage','outcome','category','version'} if stage=='controller-libc' else
                    {'stage','outcome','category','status'} if stage in ('owner-ancestor','owner-exit','owner-stderr') else
                    {'stage','outcome','category'})
        if (not isinstance(row, dict) or set(row) != expected or
                row['stage'] not in STAGES or row['outcome'] not in ('passed','failed') or
                row['category'] not in CATEGORIES or
                (row['outcome']=='passed') != (row['category']=='none')):
            raise ValueError('event unavailable')
        if row['stage']=='controller-libc' and (row['outcome']!='passed' or
                not isinstance(row['version'],str) or
                not re.fullmatch(r'(?:[0-9]{1,2}\.[0-9]{1,3}|unavailable)',row['version'])):
            raise ValueError('libc version unavailable')
        statuses={'owner-ancestor':{'admitted','owner-mismatch','write-permission','symlink','unavailable'},
                  'owner-exit':{'running','exit-zero','exit-nonzero','signaled','unavailable'},
                  'owner-stderr':{'glibc-version-missing','loader-refused','launcher-refused','glibc-weak-warning','unavailable'}}
        if row['stage'] in statuses and (row['outcome']!='passed' or row['status'] not in statuses[row['stage']]):
            raise ValueError('owner status unavailable')
        result.append(row)
    if len(result)>64: raise ValueError('events unavailable')
    return result


def ancestor_status(path):
    """Closed observation of the pinned launcher's no-follow ancestor predicates."""
    try:
        for part in (path, *path.parents):
            metadata=part.lstat()
            if stat.S_ISLNK(metadata.st_mode): return 'symlink'
            if metadata.st_mode & 0o022: return 'write-permission'
            if metadata.st_uid not in (0,os.geteuid()): return 'owner-mismatch'
    except OSError:
        return 'unavailable'
    return 'admitted'


def controller_libc():
    try:
        value=os.confstr('CS_GNU_LIBC_VERSION')
    except (OSError, ValueError):
        return 'unavailable'
    match=re.fullmatch(r'glibc ([0-9]{1,2}\.[0-9]{1,3})',value or '')
    return match.group(1) if match else 'unavailable'


def initialization_label(stderr):
    if re.search(rb"(?<!weak )version [`']GLIBC_2\.39['`] not found",stderr):
        return 'glibc_version_missing'
    if b'Fresh cache initialization failed.' in stderr:
        return 'initialization_refused'
    return 'initialization'


def owner_exit_status(pidfd):
    try:
        result=os.waitid(os.P_PIDFD,pidfd,os.WEXITED|os.WNOHANG|os.WNOWAIT)
    except (OSError, ValueError):
        return 'unavailable'
    if result is None: return 'running'
    if result.si_code == os.CLD_EXITED: return 'exit-zero' if result.si_status==0 else 'exit-nonzero'
    if result.si_code in (os.CLD_KILLED,os.CLD_DUMPED): return 'signaled'
    return 'unavailable'


def owner_stderr_status(raw):
    if len(raw)>4096: return 'unavailable'
    if initialization_label(raw)=='glibc_version_missing': return 'glibc-version-missing'
    if b'error while loading shared libraries:' in raw: return 'loader-refused'
    if b'Service Lasso could not launch the verified client.' in raw: return 'launcher-refused'
    if re.search(rb"weak version [`']GLIBC_2\.39['`] not found",raw): return 'glibc-weak-warning'
    return 'unavailable'


def drain_bounded(reader,limit=4096):
    data=bytearray()
    overflow=False
    while True:
        chunk=reader(65536)
        if not chunk: return bytes(data),overflow
        room=max(0,limit-len(data))
        data.extend(chunk[:room])
        if len(chunk)>room: overflow=True


class OwnerCapture:
    """Drain all stderr while retaining at most 4096 bytes in memory."""
    def __init__(self):
        self.reader,self.writer=os.pipe2(os.O_CLOEXEC)
        self.done=threading.Event()
        self.data=b''
        self.overflow=False
        self.failed=False
        self.thread=None

    def start(self):
        os.close(self.writer)
        self.writer=None
        def run():
            try:
                self.data,self.overflow=drain_bounded(lambda size:os.read(self.reader,size))
            except OSError:
                self.failed=True
            finally:
                os.close(self.reader)
                self.reader=None
                self.done.set()
        self.thread=threading.Thread(target=run,daemon=True)
        try:
            self.thread.start()
        except BaseException:
            self.thread=None
            raise

    def status(self):
        if not self.done.wait(1) or self.failed or self.overflow:
            return 'unavailable'
        return owner_stderr_status(self.data)

    def close(self):
        if self.writer is not None:
            os.close(self.writer)
            self.writer=None
        if self.thread is None and self.reader is not None:
            os.close(self.reader)
            self.reader=None
        elif self.thread is not None:
            self.done.wait(1)


def summarize(events, containment_status, target):
    if containment_status not in ('completed','timeout','failed','invalid','unavailable'):
        raise ValueError('containment unavailable')
    primary=[row for row in events if row['stage']=='primary']
    cleanup=[row for row in events if row['stage']=='cleanup']
    reap=[row for row in events if row['stage']=='reap']
    if len(primary)>1 or len(cleanup)>1 or len(reap)>1:
        raise ValueError('duplicate stage')
    cleanup_status='unverified'
    if ((cleanup and cleanup[0]['outcome']=='failed') or
            (reap and reap[0]['outcome']=='failed')):
        cleanup_status='failed'
    elif cleanup and reap and cleanup[0]['outcome']=='passed' and reap[0]['outcome']=='passed':
        cleanup_status='reaped'
    complete=(containment_status=='completed' and len(primary)==1 and cleanup_status=='reaped')
    return {'schema':'service-lasso.si15.v1','qualified':False,'target':target,
            'scope':'initialization-and-first-owner',
            'outcome':'observed' if complete else 'partial' if events else 'unavailable',
            'containment':containment_status,'cleanup':cleanup_status,'events':events}


def verify_tree():
    h=hashlib.sha256()
    for file in sorted(ROOT.iterdir(),key=lambda item:item.name):
        if not file.is_file() or file.is_symlink(): raise ValueError('source unavailable')
        h.update(file.name.encode('ascii')+b'\0'+hashlib.sha256(file.read_bytes()).digest())
    if h.hexdigest()!=TREE: raise ValueError('source unavailable')


def observe(source, fixture, zip_bytes, build_record, target):
    verify_tree()
    pins=artifacts.pins(ROOT/'pins.json')
    host=pins['targets'][target]
    temp=Path(os.environ['RUNNER_TEMP'])
    if not temp.is_absolute() or temp.is_symlink() or not temp.is_dir():
        raise ValueError('temporary root unavailable')
    root=Path(tempfile.mkdtemp(prefix='si15-generated-',dir=temp))
    home=setup.prepare(source,fixture,root,zip_bytes,host,target,build_record)
    executable=home/'service-lasso'
    env={'HOME':str(home),'TMPDIR':str(home/'tmp'),'PATH':'','TERM':'xterm-256color'}
    sys.path.insert(0,str(Path(source)/'rust/acceptance'))
    import owner
    with Path(fixture).open('rb') as binary:
        images=dict(host['core']['images'],fixture=hashlib.file_digest(binary,'sha256').hexdigest())
    reader,writer=os.pipe2(os.O_CLOEXEC|os.O_NONBLOCK)

    def emit(stage,outcome,error=None,version=None,classified=None,status=None):
        if stage not in STAGES: return
        selected='none' if outcome=='passed' else classified or category(error)
        if selected not in CATEGORIES: return
        item={'stage':stage,'outcome':outcome,'category':selected}
        if stage=='controller-libc': item['version']=version
        if stage in ('owner-ancestor','owner-exit','owner-stderr'): item['status']=status
        try: os.write(writer,json.dumps(item,separators=(',',':')).encode()+b'\n')
        except OSError: pass

    def tracked(stage, function):
        def wrapper(*args,**kwargs):
            try: result=function(*args,**kwargs)
            except BaseException as error:
                emit(stage,'failed',error)
                raise
            emit(stage,'passed')
            return result
        return wrapper

    original_spawn=owner.subprocess.Popen
    original_ready,original_request=owner.ready,owner.request
    original_worker,original_lifecycle=owner.worker,owner.lifecycle
    original_hold,original_matches=owner.Custody.hold,context.BoundContext.matches

    def held(custody,pid,role,image):
        label='custody-'+role
        return tracked(label,original_hold)(custody,pid,role,image)

    def matched(bound,pid):
        result=original_matches(bound,pid)
        emit('context','passed' if result else 'failed',None)
        return result

    def callback(_gate):
        emit('controller-libc','passed',version=controller_libc())
        emit('owner-ancestor','passed',status=ancestor_status(home))
        first=None
        capture=None
        owner_pidfd=None
        try:
            try:
                with tempfile.TemporaryFile(dir=root) as diagnostic:
                    init=subprocess.run([str(executable),'init-fresh-operator-cache'],cwd=home,env=env,
                                        input=b'',stdout=subprocess.DEVNULL,stderr=diagnostic,
                                        timeout=20,preexec_fn=network.drop_exec_privileges)
                    diagnostic.seek(0)
                    closed=diagnostic.read(4097)
                if len(closed)>4096: raise ValueError('initialization')
                if init.returncode:
                    raise ValueError(initialization_label(closed))
            except BaseException as error:
                emit('initialization','failed',error)
                raise
            emit('initialization','passed')
            def spawn(*args,**kwargs):
                nonlocal capture,owner_pidfd
                if kwargs.get('stderr') != subprocess.DEVNULL:
                    raise ValueError('unexpected spawn')
                capture=OwnerCapture()
                kwargs['stderr']=capture.writer
                try:
                    process=tracked('spawn',original_spawn)(*args,**kwargs)
                except BaseException:
                    capture.close()
                    raise
                try:
                    owner_pidfd=os.pidfd_open(process.pid)
                except OSError:
                    owner_pidfd=None
                try:
                    capture.start()
                except BaseException:
                    if process.poll() is None:
                        os.killpg(process.pid,signal.SIGKILL)
                        process.wait(timeout=10)
                    capture.close()
                    raise
                return process
            def observed_ready(*args,**kwargs):
                return tracked('owner-ready',original_ready)(*args,**kwargs)
            owner.subprocess.Popen=spawn
            owner.ready=observed_ready
            owner.request=tracked('service-start',original_request)
            owner.worker=tracked('worker-tree',original_worker)
            owner.lifecycle=tracked('lifecycle',original_lifecycle)
            owner.Custody.hold=held
            context.BoundContext.matches=matched
            first=owner.OwnedRuntime(executable,home,env,images,context.BoundContext())
            first.start()
            emit('primary','passed')
        except BaseException as error:
            emit('primary','failed',error)
            if first is not None and first.process is not None:
                status=owner_exit_status(owner_pidfd) if owner_pidfd is not None else 'unavailable'
                emit('owner-exit','passed',status=status)
                status=capture.status() if capture is not None else 'unavailable'
                emit('owner-stderr','passed',status=status)
        finally:
            if first is not None:
                try:
                    first.close()
                except BaseException as error:
                    emit('cleanup','failed',classified=cleanup_category(error,first.complete_tree))
                else:
                    emit('cleanup','passed')
                    try: containment.reap_to_empty(20)
                    except BaseException as error: emit('reap','failed',error)
                    else: emit('reap','passed')
            if capture is not None:
                capture.close()
            if owner_pidfd is not None:
                os.close(owner_pidfd)
        return {'schema':'service-lasso.si10.v1','qualified':False,'target':target,
                'outcome':'unavailable','stage':'first-owner','cleanup':'unverified'}

    containment_status='unavailable'
    expected={'schema':'service-lasso.si10.v1','qualified':False,'target':target,
              'outcome':'unavailable','stage':'first-owner','cleanup':'unverified'}
    try:
        result=containment.run_init(callback,timeout=120)
        containment_status='completed' if result==expected else 'invalid'
    except TimeoutError:
        containment_status='timeout'
    except BaseException:
        containment_status='failed'
    finally:
        os.close(writer)
    data=bytearray()
    try:
        while True:
            try: part=os.read(reader,MAX+1-len(data))
            except BlockingIOError: break
            if not part: break
            data.extend(part)
            if len(data)>MAX: raise ValueError('events unavailable')
    finally:
        os.close(reader)
    events=validate_events(bytes(data))
    return summarize(events,containment_status,target)


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--source',required=True)
    parser.add_argument('--fixture',required=True)
    parser.add_argument('--artifact-zip',required=True)
    parser.add_argument('--build-record',required=True)
    parser.add_argument('--target',required=True,choices=('linux-x64','linux-arm64'))
    args=parser.parse_args()
    archive=Path(args.artifact_zip)
    if archive.is_symlink() or not archive.is_file() or archive.stat().st_size>artifacts.MAX_ARCHIVE:
        raise ValueError('archive unavailable')
    result=observe(Path(args.source),Path(args.fixture),archive.read_bytes(),
                   json.loads(Path(args.build_record).read_bytes()),args.target)
    print(json.dumps(result,sort_keys=True))
    if result['outcome']!='observed': raise SystemExit(1)


if __name__=='__main__':
    try: main()
    except Exception:
        print(json.dumps({'schema':'service-lasso.si15.v1','qualified':False,'outcome':'unavailable'},sort_keys=True))
        raise SystemExit(1)
