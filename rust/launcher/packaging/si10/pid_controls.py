"""Generated-only native PID custody controls. DO NOT RUN before review."""
import json
import os
from pathlib import Path
import select
import signal
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import containment


def _children(pid):
    path = Path(f'/proc/{pid}/task/{pid}/children')
    values = path.read_text().split()
    if not all(value.isdecimal() and int(value) > 1 for value in values):
        raise ValueError('children_unavailable')
    return {int(value) for value in values}


def adoption(gate):
    read_fd, write_fd = os.pipe2(os.O_CLOEXEC)
    first = os.fork()
    if first == 0:
        os.close(write_fd)
        orphan = os.fork()
        if orphan == 0:
            try:
                if os.read(read_fd, 1) != b'x':
                    os._exit(1)
                os._exit(0)
            except BaseException:
                os._exit(1)
        os.close(read_fd)
        os._exit(0)
    os.close(read_fd)
    try:
        if os.waitpid(first, 0)[1] != 0:
            raise ValueError('intermediate_failure')
        try:
            containment.reap_to_empty(.25)
        except TimeoutError:
            pass
        else:
            raise ValueError('live_orphan_not_detected')
        os.write(write_fd, b'x')
    finally:
        os.close(write_fd)
    gate('first')
    gate('second')
    return {'outcome':'observed', 'adoptedOrphanBlocked':True}


def parent_death():
    read_fd, write_fd = os.pipe2(os.O_CLOEXEC)
    worker = os.fork()
    if worker == 0:
        os.close(read_fd)
        def wait_inside(_gate):
            os.write(write_fd, b'r')
            while True:
                signal.pause()
        try:
            containment.run_init(wait_inside, timeout=30)
        except BaseException:
            pass
        os._exit(1)
    os.close(write_fd)
    held = None
    try:
        if not select.select([read_fd], [], [], 20)[0] or os.read(read_fd, 1) != b'r':
            raise ValueError('init_unavailable')
        descendants = _children(worker)
        if len(descendants) != 1:
            raise ValueError('init_identity')
        pid = next(iter(descendants))
        held = os.pidfd_open(pid)
        if (select.select([held], [], [], 0)[0] or _children(worker) != {pid} or
                os.stat(f'/proc/{pid}/ns/pid').st_ino == os.stat('/proc/self/ns/pid').st_ino):
            raise ValueError('init_identity')
        os.kill(worker, signal.SIGKILL)
        os.waitpid(worker, 0)
        worker = None
        if not select.select([held], [], [], 15)[0]:
            raise ValueError('namespace_teardown_unavailable')
    finally:
        if worker is not None:
            try:
                os.kill(worker, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(worker, 0)
        if held is not None:
            try:
                if not select.select([held], [], [], 0)[0]:
                    signal.pidfd_send_signal(held, signal.SIGKILL)
                    if not select.select([held], [], [], 15)[0]:
                        raise ValueError('forced_teardown_unverified')
            finally:
                os.close(held)
        os.close(read_fd)


def main():
    if sys.argv[1:] == ['adoption']:
        result = containment.run_init(adoption, timeout=30)
        if result != {'outcome':'observed', 'adoptedOrphanBlocked':True}:
            raise ValueError('adoption_unavailable')
        print(json.dumps({'schema':'service-lasso.si10-pid-control.v1',
                          'qualified':False, 'adoptedOrphanBlocked':True}))
    elif sys.argv[1:] == ['parent-death']:
        parent_death()
        print(json.dumps({'schema':'service-lasso.si10-pid-control.v1',
                          'qualified':False, 'parentDeathObserved':True}))
    else:
        raise ValueError('control_mode')


if __name__ == '__main__':
    try:
        main()
    except Exception:
        print(json.dumps({'schema':'service-lasso.si10-pid-control.v1',
                          'qualified':False, 'outcome':'unavailable'}))
        raise SystemExit(1)
