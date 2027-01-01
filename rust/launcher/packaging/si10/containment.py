"""Proposed PID-namespace init/reaper; unexecuted, pending distinct review."""
import ctypes
import errno
import json
import os
from pathlib import Path
import select
import signal
import time

CLONE_NEWNS = 0x00020000
CLONE_NEWUSER = 0x10000000
CLONE_NEWPID = 0x20000000
MS_REC = 16384
MS_PRIVATE = 1 << 18
MAX_RECEIPT = 8192
PR_SET_PDEATHSIG = 1


def _call(result, label):
    if result != 0:
        raise OSError(ctypes.get_errno(), label)


def _write(path, value):
    with open(path, 'w', encoding='ascii') as output:
        output.write(value)


def _private_mounts():
    for line in Path('/proc/self/mountinfo').read_text().splitlines():
        parts = line.split(' - ', 1)
        if len(parts) != 2:
            return False
        fields = parts[0].split()
        if len(fields) < 6 or any(x.startswith(('shared:', 'master:', 'propagate_from:')) for x in fields[6:]):
            return False
    return True


def reap_to_empty(timeout, waiter=os.waitpid, clock=time.monotonic, pause=time.sleep):
    deadline = clock() + timeout
    while True:
        try:
            pid, _status = waiter(-1, os.WNOHANG)
        except ChildProcessError:
            return
        if pid == 0:
            if clock() >= deadline:
                raise TimeoutError('descendants_remain')
            pause(.05)
        elif pid < 0:
            raise ValueError('reap_unavailable')


def collect_receipt(read_fd, held, timeout, selector=select.select, reader=os.read, clock=time.monotonic):
    deadline = clock() + timeout
    chunks = bytearray()
    eof = False
    exited = False
    while not (eof and exited):
        remaining = deadline - clock()
        if remaining <= 0:
            raise TimeoutError('init_timeout')
        ready, _, _ = selector(([read_fd] if not eof else []) + ([held] if not exited else []), [], [], remaining)
        if not ready:
            raise TimeoutError('init_timeout')
        if read_fd in ready:
            part = reader(read_fd, MAX_RECEIPT + 1 - len(chunks))
            if not part:
                eof = True
            else:
                chunks.extend(part)
                if len(chunks) > MAX_RECEIPT:
                    raise ValueError('receipt_limit')
        if held in ready:
            exited = True
    if not chunks:
        raise ValueError('receipt_unavailable')
    return bytes(chunks)


def _enter_init(uid, gid, libc):
    if os.getpid() != 1 or os.geteuid() != uid or os.getegid() != gid:
        raise ValueError('pid_or_identity')
    # Mount procfs only after entering the new PID namespace. Isolate that
    # mount again so the outer bootstrap retains its original procfs view.
    _call(libc.unshare(CLONE_NEWNS), 'init_mount_namespace')
    _call(libc.mount(None, b'/', None, MS_REC | MS_PRIVATE, None), 'private_mounts')
    _call(libc.mount(b'proc', b'/proc', b'proc', 0, None), 'private_proc')
    if os.readlink('/proc/self') != '1' or not _private_mounts():
        raise ValueError('proc_or_mount_binding')


def run_init(callback, timeout=120):
    """Run callback in PID 1; return its closed receipt only on clean init exit.

    The callback must separately verify owner/client identities, invoke the
    supplied first and second ECHILD gates in order, and return only fixed
    allowlisted data. This must run in a dedicated sacrificial subprocess. Failure or forced teardown cannot produce a success receipt.
    """
    uid, gid = os.geteuid(), os.getegid()
    libc = ctypes.CDLL(None, use_errno=True)
    _call(libc.unshare(CLONE_NEWUSER), 'user_namespace')
    _write('/proc/self/setgroups', 'deny\n')
    _write('/proc/self/uid_map', f'{uid} {uid} 1\n')
    _write('/proc/self/gid_map', f'{gid} {gid} 1\n')
    if os.geteuid() != uid or os.getegid() != gid:
        raise ValueError('identity_changed')
    _call(libc.unshare(CLONE_NEWNS | CLONE_NEWPID), 'pid_namespace')
    _call(libc.mount(None, b'/', None, MS_REC | MS_PRIVATE, None), 'private_mounts')
    read_fd, write_fd = os.pipe2(os.O_CLOEXEC)
    parent_fd = os.pidfd_open(os.getpid())
    try:
        child = os.fork()
    except BaseException:
        os.close(parent_fd)
        os.close(read_fd)
        os.close(write_fd)
        raise
    if child == 0:
        os.close(read_fd)
        try:
            _call(libc.prctl(PR_SET_PDEATHSIG, signal.SIGKILL, 0, 0, 0), 'parent_death_signal')
            if select.select([parent_fd], [], [], 0)[0]:
                raise ValueError('parent_exited')
            os.close(parent_fd)
            _enter_init(uid, gid, libc)
            completed = []
            def phase_gate(name):
                expected = ('first', 'second')
                if len(completed) >= len(expected) or name != expected[len(completed)]:
                    raise ValueError('phase_order')
                reap_to_empty(20)
                completed.append(name)
            result = callback(phase_gate)
            if result.get('outcome') == 'observed':
                if completed != ['first', 'second']:
                    raise ValueError('phase_gates_missing')
                reap_to_empty(20)
            else:
                stages = {'initialization', 'first-owner', 'first-cli', 'first-tui',
                          'first-data', 'first-cache', 'first-exit', 'first-reap', 'network-isolation', 'second-owner',
                          'second-data', 'second-cli', 'second-tui', 'second-cache', 'second-exit', 'second-reap'}
                if (set(result) != {'schema','qualified','target','outcome','stage','cleanup'} or
                        result['schema'] != 'service-lasso.si10.v1' or result['qualified'] is not False or
                        result['target'] not in ('linux-x64','linux-arm64') or
                        result['outcome'] != 'unavailable' or result['stage'] not in stages or
                        result['cleanup'] != 'unverified'):
                    raise ValueError('failure_receipt_shape')
            payload = json.dumps(result, sort_keys=True).encode()
            if not payload or len(payload) > MAX_RECEIPT:
                raise ValueError('receipt_limit')
            view = memoryview(payload)
            while view:
                written = os.write(write_fd, view)
                if written <= 0:
                    raise ValueError('receipt_write')
                view = view[written:]
            os.close(write_fd)
            os._exit(0)
        except BaseException:
            os.close(write_fd)
            os._exit(1)
    os.close(parent_fd)
    os.close(write_fd)
    held = None
    try:
        held = os.pidfd_open(child)
        payload = collect_receipt(read_fd, held, timeout)
        _pid, status = os.waitpid(child, 0)
        child = None
        if not os.WIFEXITED(status) or os.WEXITSTATUS(status) != 0:
            raise ValueError('init_failed')
        return json.loads(payload)
    finally:
        if child is not None:
            # The child remains unreaped, so its PID cannot be recycled here.
            if held is not None:
                signal.pidfd_send_signal(held, signal.SIGKILL)
            else:
                os.kill(child, signal.SIGKILL)
            os.waitpid(child, 0)
        if held is not None:
            os.close(held)
        if read_fd is not None:
            os.close(read_fd)
