"""Closed-status namespace preflight; no fixture or prior reader is opened."""
import json, os, subprocess, sys
from pathlib import Path


def main():
    read_fd, write_fd = os.pipe()
    uid, gid = os.getuid(), os.getgid()
    pid = os.fork()
    if pid == 0:
        os.close(read_fd)
        stage = 'user_namespace'
        try:
            os.unshare(os.CLONE_NEWUSER)
            stage = 'setgroups'
            Path('/proc/self/setgroups').write_text('deny')
            stage = 'uid_map'
            Path('/proc/self/uid_map').write_text(f'0 {uid} 1\n')
            stage = 'gid_map'
            Path('/proc/self/gid_map').write_text(f'0 {gid} 1\n')
            stage = 'mount_pid_namespace'
            os.unshare(os.CLONE_NEWNS | os.CLONE_NEWPID)
            stage = 'private_pid'
            nested = os.fork()
            if nested == 0:
                try:
                    if os.getpid() != 1: raise ValueError('pid')
                    code = subprocess.run(['/usr/bin/mount','--make-rprivate','/'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10).returncode
                    result = {'stage':'mount_propagation','status':'ok' if code == 0 else 'failed','code':code}
                except BaseException as exc:
                    result = {'stage':'mount_propagation','status':'failed','error':type(exc).__name__ if type(exc).__name__ in ('OSError','TimeoutExpired') else 'other','errno':getattr(exc,'errno',None)}
                os.write(write_fd, json.dumps(result).encode()); os._exit(0)
            os.close(write_fd)
            _, status = os.waitpid(nested,0)
            os._exit(0 if os.waitstatus_to_exitcode(status)==0 else 1)
        except BaseException as exc:
            result = {'stage':stage,'status':'failed','error':type(exc).__name__ if type(exc).__name__ in ('AttributeError','OSError','PermissionError','FileNotFoundError') else 'other','errno':getattr(exc,'errno',None)}
            os.write(write_fd,json.dumps(result).encode()); os._exit(1)
    os.close(write_fd)
    data=os.read(read_fd,4096); os.close(read_fd)
    _, status=os.waitpid(pid,0)
    try: result=json.loads(data)
    except (ValueError,UnicodeDecodeError): result={'stage':'unavailable','status':'failed'}
    print(json.dumps(result,sort_keys=True))
    return 0 if os.waitstatus_to_exitcode(status)==0 and result.get('status')=='ok' else 1

if __name__ == '__main__': sys.exit(main())
