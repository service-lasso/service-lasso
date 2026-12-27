"""Actual original-owner death around a generated Linux one-file EXCHANGE."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

from generated_writer_kill import command, digest, image, ready


def require(value, reason):
    if not value:
        raise ValueError(reason)


def identity(path):
    stat = path.lstat()
    require(not path.is_symlink(), 'redirected generated exchange member')
    return dict(dev=stat.st_dev, ino=stat.st_ino)


def execute(core, core_sha, previous, previous_sha, current, current_sha):
    require(sys.platform == 'linux' and os.uname().machine == 'x86_64', 'Linux x64 only')
    participants = [(core, core_sha), (previous, previous_sha), (current, current_sha)]
    def pinned():
        for path, expected in participants:
            require(path.is_absolute() and not path.is_symlink() and digest(path) == expected,
                    'generated participant identity changed')
    pinned()
    root = Path(tempfile.mkdtemp(prefix='sl2515-exchange-kill-'))
    os.chmod(root, 0o700)
    rows = []
    try:
        for seam in ['before-exchange', 'after-exchange', 'witness-committed', 'receipt-committed']:
            trial = root / seam
            trial.mkdir(mode=0o700)
            with (trial / 'generated-writer-child').open('xb') as marker:
                os.fchmod(marker.fileno(), 0o600)
                marker.write(b'generated-writer-child-v1\n')
            env = dict(os.environ, PATH='', SL2515_GENERATED_CHILD_ROOT=str(trial),
                       SL2515_GENERATED_CHILD_PHASE=seam)
            child = subprocess.Popen(command(core, 'exchange_kill_child'), env=env,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
            try:
                ready(child, b'SL2515-EXCHANGE-READY')
                child.kill()
                child.wait(timeout=5)
                require(child.returncode == -signal.SIGKILL, 'original exchange owner did not die')
            finally:
                if child.poll() is None:
                    child.kill()
                child.communicate(timeout=5)
            work = trial / 'work'
            state = json.loads((work / '.service-lasso/native-state/state.json').read_bytes())
            prior = state['documents']['generated-config-v1']
            intent = state['documents']['generated-config-exchange-v1']
            require(state['minimumReaderVersion'] == 3 and
                    state['documents']['lifecycle-v1']['generated_config_exchange_epoch'] == 1,
                    'missing reader/intent fence')
            phase = {'before-exchange': 'prepared', 'after-exchange': 'prepared',
                     'witness-committed': 'exchanged', 'receipt-committed': 'committed'}[seam]
            require(intent['phase'] == phase, 'wrong durable exchange phase')
            require((intent['witness'] is not None) == (phase in ['exchanged', 'committed']),
                    'uncommitted exchange witness')
            parent = work / '.service-lasso/native-state/services/run/demo'
            accepted = parent / prior['target']
            backup = parent / intent['candidate']['name']
            changed = intent['changed']
            old = next(f for f in prior['files'] if f['path'] == changed)
            new = next(f for f in intent['candidate']['files'] if f['path'] == changed)
            exchanged = seam != 'before-exchange'
            require(identity(accepted / changed) == (new if exchanged else old)['identity'] and
                    identity(backup / changed) == (old if exchanged else new)['identity'],
                    'original exchanged inode lost')
            require(identity(accepted) == prior['root'], 'accepted cwd changed')
            for directory in prior['directories']:
                require(identity(accepted / directory['path']) == directory['identity'],
                        'original directory changed')
            for fact in prior['files']:
                if fact['path'] != changed:
                    path = accepted / fact['path']
                    stat = path.lstat()
                    require(identity(path) == fact['identity'] and digest(path) == fact['sha256'] and
                            stat.st_size == fact['size'] and
                            [stat.st_mtime_ns // 10**9, stat.st_mtime_ns % 10**9] == fact['modified'] and
                            [stat.st_ctime_ns // 10**9, stat.st_ctime_ns % 10**9] == fact['changed'],
                            'unchanged generated file was rewritten')
            require(state['documents']['lifecycle-v1']['data_paths']['demo'] == prior['target'],
                    'accepted cwd selection changed')
            refused = 0
            for reader in [previous, current]:
                for mode in ['inspect', 'commit', 'hold']:
                    before = image(trial)
                    result = subprocess.run([reader, work, mode], env=dict(os.environ, PATH=''),
                        capture_output=True, timeout=10)
                    require(result.returncode != 0 and b'unsupported' in result.stderr.lower() and
                            image(trial) == before, 'ordinary reader admitted exchange state')
                    refused += 1
            before = image(trial)
            result = subprocess.run(command(core, 'exchange_inspect_child'), env=env,
                capture_output=True, timeout=10)
            if seam == 'after-exchange':
                require(result.returncode != 0 and b'SL2515-EXCHANGE-INSPECTED:' not in result.stdout,
                        'missing post-exchange witness inferred an outcome')
            else:
                require(result.returncode == 0 and
                        ('SL2515-EXCHANGE-INSPECTED:' + phase).encode() in result.stdout.splitlines(),
                        'known exchange state did not validate read-only')
            require(image(trial) == before, 'exchange inspection wrote or replayed')
            pinned()
            rows.append(dict(seam=seam, originalOwnerKilledAndWaited=True, durablePhase=phase,
                ordinaryReaderRefusals=refused, originalInodesRetained=True,
                cwdDataStateAndUnchangedFilesPreserved=True,
                missingWitnessRefused=seam == 'after-exchange', readOnly=True))
        pinned()
    except BaseException:
        print(f'Retained failed generated exchange fixture: {root}', file=sys.stderr)
        raise
    # Keep the deliberately uncertain post-kernel root and both original inodes
    # for distinct review. The issue owner records later permitted disposition.
    return dict(sourceScope='generated-linux-x64-one-file-forward', phases=rows,
        ordinaryReaderRefusals=24, coreTestSha256=core_sha,
        previousStateSha256=previous_sha, currentStateSha256=current_sha,
        retainedGeneratedRoot=str(root), qualified=False, rollback=False,
        normalRuntimeActivation=False, recovery=False, launch=False)


if __name__ == '__main__':
    require(len(sys.argv) == 7, 'core/hash, previous/hash and current/hash required')
    print(json.dumps(execute(Path(sys.argv[1]).resolve(), sys.argv[2],
        Path(sys.argv[3]).resolve(), sys.argv[4], Path(sys.argv[5]).resolve(), sys.argv[6])))
