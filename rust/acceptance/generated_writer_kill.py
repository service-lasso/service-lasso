"""Generated Linux x64 test-only fresh writer death; no recovery or launch authority."""
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

PREFIX = 'runtime::generated_config::writer::tests::generated_writer_'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def image(root):
    result = {}
    for path in [root, *sorted(root.rglob('*'))]:
        stat = path.lstat()
        if path.is_symlink():
            raise ValueError('redirected generated proof path')
        result[str(path.relative_to(root))] = [stat.st_dev, stat.st_ino, stat.st_mode,
            stat.st_nlink, stat.st_uid, stat.st_gid, stat.st_size,
            stat.st_mtime_ns, stat.st_ctime_ns, digest(path) if path.is_file() else None]
    return result


def command(core, suffix):
    return [str(core), '--exact', PREFIX + suffix, '--ignored', '--nocapture', '--color', 'never']


def ready(child, marker=b'SL2515-WRITER-READY'):
    deadline = time.monotonic() + 15
    buffered = b''
    total = 0
    with selectors.DefaultSelector() as watch:
        watch.register(child.stdout, selectors.EVENT_READ)
        while time.monotonic() < deadline:
            if not watch.select(max(0, deadline - time.monotonic())):
                break
            block = os.read(child.stdout.fileno(), 1024)
            total += len(block)
            if not block or total > 4096:
                break
            buffered += block
            while b'\n' in buffered:
                line, buffered = buffered.split(b'\n', 1)
                if line == marker:
                    return
    raise ValueError('generated child did not acknowledge exact writer seam')


def no_contact(listener):
    try:
        connection, _ = listener.accept()
    except BlockingIOError:
        return
    connection.close()
    raise ValueError('read-only inspection contacted the selected port')


def execute(core, core_sha, old, old_sha, current, current_sha):
    if sys.platform != 'linux' or os.uname().machine != 'x86_64':
        raise ValueError('Linux x64 generated proof only')
    participants = [(core, core_sha), (old, old_sha), (current, current_sha)]
    def identities():
        for path, expected in participants:
            if not path.is_absolute() or path.is_symlink() or digest(path) != expected:
                raise ValueError('generated participant identity changed')
    identities()
    tmp = Path(tempfile.mkdtemp(prefix='sl2515-writer-kill-'))
    os.chmod(tmp, 0o700)
    rows = []
    try:
        admission_refusals = 0
        for case in ['marker', 'phase', 'extra', 'privacy']:
            root = tmp / ('admission-' + case)
            root.mkdir(mode=0o700)
            marker = root / 'generated-writer-child'
            with marker.open('xb') as output:
                os.fchmod(output.fileno(), 0o600)
                output.write(b'foreign-marker\n' if case == 'marker' else b'generated-writer-child-v1\n')
            if case == 'extra':
                (root / 'foreign').write_bytes(b'preserve')
            if case == 'privacy':
                os.chmod(root, 0o750)
            before = image(root)
            env = dict(os.environ, PATH='', SL2515_GENERATED_CHILD_ROOT=str(root),
                SL2515_GENERATED_CHILD_PHASE='unknown' if case == 'phase' else 'prepared')
            result = subprocess.run(command(core, 'kill_child'), env=env,
                capture_output=True, timeout=10)
            if result.returncode == 0 or b'SL2515-WRITER-READY' in result.stdout or image(root) != before:
                raise ValueError('generated child admission refusal changed original root')
            admission_refusals += 1
        for phase in ['prepared', 'published', 'committed']:
            root = tmp / phase
            root.mkdir(mode=0o700)
            marker = root / 'generated-writer-child'
            with marker.open('xb') as output:
                os.fchmod(output.fileno(), 0o600)
                output.write(b'generated-writer-child-v1\n')
            env = dict(os.environ, PATH='', SL2515_GENERATED_CHILD_ROOT=str(root),
                SL2515_GENERATED_CHILD_PHASE=phase)
            child = subprocess.Popen(command(core, 'kill_child'), env=env,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
            try:
                ready(child)
                child.kill()
                child.wait(timeout=5)
                if child.returncode != -signal.SIGKILL:
                    raise ValueError('original generated child did not exit after kill')
            finally:
                if child.poll() is None:
                    child.kill()
                child.communicate(timeout=5)
            work = root / 'work'
            state = json.loads((work / '.service-lasso/native-state/state.json').read_bytes())
            record = state['documents']['generated-config-v1']
            expected_phase = 'committed' if phase == 'committed' else 'prepared'
            if record['phase'] != expected_phase or state['minimumReaderVersion'] != 3:
                raise ValueError('unexpected durable fresh writer phase')
            base = work / '.service-lasso/native-state/services/run/demo'
            if (base / record['target']).exists() != (phase != 'prepared'):
                raise ValueError('accepted generated directory disagrees with actual kill seam')
            if phase != 'prepared':
                selected = int(record['selection'][0].rsplit(':', 1)[1])
                if (base / record['target'] / 'settings/port').read_text() != str(selected):
                    raise ValueError('actual selected render differs from durable receipt')
            refused = 0
            for reader, _ in participants[1:]:
                for mode in ['inspect', 'commit', 'hold']:
                    before = image(root)
                    result = subprocess.run([reader, work, mode], capture_output=True, timeout=10,
                        env=dict(os.environ, PATH=''))
                    if result.returncode == 0 or b'unsupported' not in result.stderr.lower() or image(root) != before:
                        raise ValueError('ordinary reader did not refuse before writes/readiness')
                    refused += 1
            selected = int(record['selection'][0].rsplit(':', 1)[1])
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as foreign_listener:
                foreign_listener.bind(('127.0.0.1', selected))
                foreign_listener.listen()
                foreign_listener.setblocking(False)
                before = image(root)
                result = subprocess.run(command(core, 'inspect_child'), env=env,
                    capture_output=True, timeout=10)
                expected = ('SL2515-WRITER-INSPECTED:' + expected_phase).encode()
                if result.returncode != 0 or expected not in result.stdout.splitlines() or image(root) != before:
                    raise ValueError('explicit development inspection changed writer outcome')
                no_contact(foreign_listener)
                generation = base / (record['stage'] if phase == 'prepared' else record['target'])
                if phase == 'prepared':
                    path = generation / 'settings/port'
                    path.write_bytes(path.read_bytes())
                elif phase == 'published':
                    retained = work / 'retained-settings'
                    (generation / 'settings').rename(retained)
                    (generation / 'settings').mkdir(mode=0o700)
                    for leaf in ['port', 'root']:
                        shutil.copyfile(retained / leaf, generation / 'settings' / leaf)
                        os.chmod(generation / 'settings' / leaf, 0o600)
                else:
                    (generation / 'foreign').write_bytes(b'preserve')
                before = image(root)
                result = subprocess.run(command(core, 'inspect_child'), env=env,
                    capture_output=True, timeout=10)
                if result.returncode == 0 or expected in result.stdout.splitlines() or image(root) != before:
                    raise ValueError('recorded physical drift did not refuse read-only inspection')
                no_contact(foreign_listener)
            identities()
            rows.append({'seam': phase, 'originalChildKilledAndWaited': True,
                'durablePhase': expected_phase, 'ordinaryReaderRefusals': refused,
                'explicitInspectionOnly': True, 'metadataAndBytesUnchanged': True,
                'inspectionWithForeignListener': True, 'physicalDriftInspectionRefused': True,
                'imageChecksScope': 'each reader/inspection call excludes the explicit controlled fixture mutation'})
        identities()
        result = {'coreTestSha256': core_sha, 'previousStateSha256': old_sha,
            'currentStateSha256': current_sha, 'phases': rows, 'ordinaryReaderRefusals': 18,
            'inspectionDriftRefusals': 3, 'admissionRefusals': admission_refusals, 'freshWriterOnly': True, 'runtimeActivation': False, 'recovery': False,
            'launch': False, 'priorGenerationReconciliation': False, 'qualified': False}
    except BaseException:
        print(f'retained failed generated writer fixture: {tmp}', file=sys.stderr)
        raise
    else:
        shutil.rmtree(tmp)
        return result


if __name__ == '__main__':
    if len(sys.argv) != 7:
        raise SystemExit('expected core test executable/hash, previous state executable/hash, current state executable/hash')
    print(json.dumps(execute(Path(sys.argv[1]).resolve(), sys.argv[2],
        Path(sys.argv[3]).resolve(), sys.argv[4], Path(sys.argv[5]).resolve(), sys.argv[6])))
