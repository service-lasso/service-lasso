"""Closed SI-11 observation of the exact SI-10 adoption control; not yet run."""
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import sys

ROOT = Path(__file__).resolve().parent.parent/'si10'
PINS = {'containment.py':'d2051e3af64e0ccca0f605bd70b2c1cd420fcf2e2daa28a795291acc79157815',
        'pid_controls.py':'4003b44a87e94ea2949bd5305c40816b2aed25b550d366b8923575d38cfdcd26'}
STAGES = {'user_namespace','setgroups','uid_map','gid_map','pid_namespace','private_mounts',
          'parent_death_signal','init_mount_namespace','private_proc','init_bind','adoption',
          'reap_live','reap_gate','outer'}
ERRORS = {errno.EPERM:'EPERM', errno.EACCES:'EACCES', errno.EINVAL:'EINVAL',
          errno.ENOSYS:'ENOSYS', errno.ENOENT:'ENOENT', errno.EEXIST:'EEXIST',
          errno.ENOTSUP:'ENOTSUP'}
MAX = 8192


def category(error):
    return ERRORS.get(error.errno, 'other') if isinstance(error, OSError) else 'other'


def parse_events(raw):
    if len(raw) > MAX:
        raise ValueError('event_limit')
    rows = []
    for line in raw.splitlines():
        row = json.loads(line)
        if (not isinstance(row, dict) or set(row) != {'stage','outcome','category'} or
                row['stage'] not in STAGES or row['outcome'] not in ('passed','failed','expected-timeout') or
                row['category'] not in set(ERRORS.values()) | {'none','other'} or
                (row['outcome'] != 'failed' and row['category'] != 'none')):
            raise ValueError('event_shape')
        rows.append(row)
    if len(rows) > 32:
        raise ValueError('event_count')
    return rows


def observe():
    for name, pin in PINS.items():
        if hashlib.sha256((ROOT/name).read_bytes()).hexdigest() != pin:
            raise ValueError('source_mismatch')
    sys.path.insert(0, str(ROOT))
    import containment
    import pid_controls
    reader, writer = os.pipe2(os.O_CLOEXEC | os.O_NONBLOCK)

    def emit(stage, outcome, category='none'):
        if stage not in STAGES:
            return
        raw = json.dumps({'stage':stage,'outcome':outcome,'category':category}, separators=(',',':')).encode()+b'\n'
        try:
            os.write(writer, raw)
        except OSError:
            pass  # Missing events must remain unavailable, never success.

    original_call, original_write = containment._call, containment._write
    original_init, original_reap = containment._enter_init, containment.reap_to_empty

    def observed_call(result, label):
        try:
            value = original_call(result, label)
        except BaseException as error:
            emit(label, 'failed', category(error))
            raise
        emit(label, 'passed')
        return value

    def observed_write(path, value):
        label = {'/proc/self/setgroups':'setgroups', '/proc/self/uid_map':'uid_map',
                 '/proc/self/gid_map':'gid_map'}.get(path)
        try:
            result = original_write(path, value)
        except BaseException as error:
            emit(label, 'failed', category(error))
            raise
        emit(label, 'passed')
        return result

    def observed_init(uid, gid, libc):
        try:
            result = original_init(uid, gid, libc)
        except BaseException as error:
            emit('init_bind', 'failed', category(error))
            raise
        emit('init_bind', 'passed')
        return result

    def observed_reap(timeout, *args, **kwargs):
        label = 'reap_live' if timeout == .25 else 'reap_gate'
        try:
            result = original_reap(timeout, *args, **kwargs)
        except TimeoutError:
            emit(label, 'expected-timeout' if timeout == .25 else 'failed', 'none' if timeout == .25 else 'other')
            raise
        except BaseException as error:
            emit(label, 'failed', category(error))
            raise
        emit(label, 'passed')
        return result

    def observed_adoption(gate):
        try:
            result = pid_controls.adoption(gate)
        except BaseException as error:
            emit('adoption', 'failed', category(error))
            raise
        emit('adoption', 'passed')
        return result

    containment._call, containment._write = observed_call, observed_write
    containment._enter_init, containment.reap_to_empty = observed_init, observed_reap
    outcome = 'unavailable'
    try:
        result = containment.run_init(observed_adoption, timeout=30)
        if result == {'outcome':'observed','adoptedOrphanBlocked':True}:
            outcome = 'observed'
    except BaseException as error:
        emit('outer', 'failed', category(error))
    finally:
        os.close(writer)
    chunks = bytearray()
    try:
        while True:
            try:
                part = os.read(reader, MAX + 1 - len(chunks))
            except BlockingIOError:
                break
            if not part:
                break
            chunks.extend(part)
            if len(chunks) > MAX:
                raise ValueError('event_limit')
    finally:
        os.close(reader)
    rows = parse_events(bytes(chunks))
    required = {'user_namespace','setgroups','uid_map','gid_map','pid_namespace','private_mounts',
                'parent_death_signal','init_mount_namespace','private_proc','init_bind','adoption',
                'reap_live','reap_gate'}
    passed = {row['stage'] for row in rows if row['outcome'] in ('passed','expected-timeout')}
    if not rows or not required.issubset(passed) or any(row['outcome'] == 'failed' for row in rows):
        outcome = 'unavailable'
    return {'schema':'service-lasso.si11.v1','qualified':False,'outcome':outcome,
            'host':platform.machine() if platform.machine() in ('x86_64','aarch64') else 'unavailable',
            'events':rows}


if __name__ == '__main__':
    try:
        result = observe()
        print(json.dumps(result, sort_keys=True))
        if result['outcome'] != 'observed':
            raise SystemExit(1)
    except Exception:
        print(json.dumps({'schema':'service-lasso.si11.v1','qualified':False,'outcome':'unavailable'}, sort_keys=True))
        raise SystemExit(1)
