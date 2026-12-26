#!/usr/bin/env python3
"""SPEC-2194 R3: actual installed Rust TUI, one PTY/PID, private recovery driver."""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import re
import secrets
import shlex
import signal
import socket
import subprocess as sp
import tempfile
import threading
import time
import urllib.parse


def require(value, message):
    if not value:
        raise AssertionError(message)


def current_frame(frame, count, marker, previous=None):
    stamp = re.search(r'Last success\s+(\d\d:\d\d:\d\d UTC)', frame)
    return bool('Current' in frame and f'{count} total' in frame and marker in frame
                and stamp and (previous is None or stamp[1] != previous))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ('supervisor', 'engine', 'tui', 'output'):
        parser.add_argument('--' + argument, type=lambda p: Path(p).resolve(), required=True)
    args = parser.parse_args()
    require(all(p.is_file() and os.access(p, os.X_OK) for p in
                (args.supervisor, args.engine, args.tui)), 'explicit executable inputs required')
    args.output.mkdir(parents=True, exist_ok=False)
    token = secrets.token_hex(32)
    env = dict(os.environ, LASSO_PROTOTYPE_TOKEN=token,
               SERVICE_LASSO_API_TOKEN=token, LASSO_RECOVERY_DELAY_MS='6500')
    sock = 'lasso-r3-' + secrets.token_hex(8)
    events = queue.Queue()
    observed = []
    probes = []
    stop = threading.Event()
    errors = []
    server = None
    tui_pid = None
    worker_thread = None
    tmux_started = False
    summary = {'result': 'Failed', 'requirement': 'SPEC-2194 R3', 'inputs': {
        name: {'path': str(path), 'sha256': hashlib.sha256(path.read_bytes()).hexdigest()}
        for name, path in [('supervisor', args.supervisor), ('engine', args.engine), ('tui', args.tui)]}}

    def safe(text):
        require(token not in text, 'credential leaked into evidence')
        return text

    def tm(*argv, check=True):
        result = sp.run(['tmux', '-L', sock, *argv], env=env, capture_output=True,
                        text=True, check=check, timeout=5)
        return safe(result.stdout)

    def event(kind, timeout=25):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            item = events.get(timeout=max(.01, deadline-time.monotonic()))
            observed.append(item)
            if item.get('event') == kind:
                return item
        raise AssertionError('missing event ' + kind)

    def command(action, generation, **extra):
        server.stdin.write(json.dumps(dict(action=action, generation=generation, **extra)) + '\n')
        server.stdin.flush()

    def request(api, route='services?limit=100', auth=True, method='GET'):
        conn = http.client.HTTPConnection('127.0.0.1', urllib.parse.urlparse(api).port, timeout=2)
        try:
            conn.request(method, '/api/operator/v2/' + route,
                         headers={'x-service-lasso-admin-token': token} if auth else {})
            response = conn.getresponse()
            body = safe(response.read(262145).decode())
            return response.status, json.loads(body)
        finally:
            conn.close()

    def frame():
        require(int(tm('display-message', '-p', '-t', 'proof', '#{pane_pid}').strip()) == tui_pid,
                'TUI PID changed')
        os.kill(tui_pid, 0)
        return tm('capture-pane', '-p', '-t', 'proof')

    def wait_frame(label, predicate, timeout=18):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            captured = frame()
            if predicate(captured):
                (args.output / (label + '.txt')).write_text(captured)
                return captured
            time.sleep(.1)
        (args.output / (label + '-FAILED.txt')).write_text(captured)
        raise AssertionError('TUI condition timed out: ' + label)

    def freshness(label, count, marker, previous):
        captured = wait_frame(label, lambda text: current_frame(text, count, marker, previous))
        status, body = request(ready['api'])
        require(status == 200 and len(body['data']['rows']) == count, 'API inventory mismatch')
        require(marker in [row['serviceId'] for row in body['data']['rows']], 'API identity mismatch')
        stamp = re.search(r'Last success\s+(\d\d:\d\d:\d\d UTC)', captured)[1]
        runtime_status, runtime = request(ready['api'], 'stack-runtime')
        require(runtime_status == 200, 'status endpoint failed')
        generated = runtime['generatedAt']
        require(not summary.get('lastGeneratedAt') or generated > summary['lastGeneratedAt'],
                'status timestamp did not advance')
        summary['lastGeneratedAt'] = generated
        summary.setdefault('freshness', []).append(dict(stage=label, tuiTimestamp=stamp,
                                                      generatedAt=generated, count=count, marker=marker))
        return stamp

    try:
        with tempfile.TemporaryDirectory(prefix='lasso-r3-') as disposable:
            wd = Path(disposable)
            for name, count in [('initial', 2), ('candidate', 5)]:
                snapshot = {'schemaVersion': 'service-lasso-rust-snapshot.v1', 'platform': 'linux', 'arch': 'x64', 'services': [
                    {'id': f'@{name}-{i}', 'name': f'{name} proof {i}', 'enabled': True}
                    for i in range(count)]}
                (wd / (name + '.json')).write_text(json.dumps(snapshot))
            (wd / 'invalid.json').write_text('{not-json')
            server = sp.Popen([str(args.supervisor), 'recover', str(args.engine), str(wd/'initial.json')],
                              cwd=wd, env=env, stdin=sp.PIPE, stdout=sp.PIPE,
                              stderr=sp.PIPE, text=True, bufsize=1)
            def collect():
                for line in server.stdout:
                    try:
                        events.put(json.loads(safe(line)))
                    except Exception as error:
                        errors.append(type(error).__name__)
            reader = threading.Thread(target=collect, daemon=True)
            reader.start()
            ready = event('ready')
            origin = urllib.parse.urlsplit(ready['api'])
            require(origin.scheme == 'http' and origin.hostname == '127.0.0.1' and
                    origin.port and origin.netloc == f'127.0.0.1:{origin.port}' and
                    not origin.path and not origin.query and not origin.fragment, 'non-loopback endpoint')
            identity = {key: ready[key] for key in ('workerPid', 'workerAddress', 'workerIdentity')}
            def observe_worker():
                host, port = identity['workerAddress'].rsplit(':', 1)
                while not stop.is_set():
                    try:
                        with socket.create_connection((host, int(port)), timeout=.5) as connection:
                            connection.settimeout(.5)
                            value = connection.recv(4096).decode().strip()
                        probes.append((time.monotonic(), value == identity['workerIdentity']))
                    except OSError:
                        probes.append((time.monotonic(), False))
                    stop.wait(.04)
            worker_thread = threading.Thread(target=observe_worker, daemon=True)
            worker_thread.start()
            phase_boundaries = [('initial', time.monotonic())]
            require(request(ready['api'], auth=False)[0] == 401, 'unauthenticated read accepted')
            require(request(ready['api'], method='POST')[0] == 405, 'mutation accepted')
            # tmux inherits synthetic token through its private server environment; never argv.
            tm('new-session', '-d', '-x', '160', '-y', '45', '-c', str(wd), '-s', 'proof',
               'exec ' + shlex.quote(str(args.tui)) + ' --api ' + shlex.quote(ready['api']) +
               ' --token-env SERVICE_LASSO_API_TOKEN')
            tmux_started = True
            tui_pid = int(tm('display-message', '-p', '-t', 'proof', '#{pane_pid}').strip())
            exec_deadline = time.monotonic() + 3
            while Path(f'/proc/{tui_pid}/exe').resolve() != args.tui and time.monotonic() < exec_deadline:
                time.sleep(.02)
            require(Path(f'/proc/{tui_pid}/exe').resolve() == args.tui, 'PTY PID is not actual TUI')
            stamp = freshness('initial', 2, '@initial-0', None)
            cached = frame()
            require(not current_frame(cached, 5, '@candidate-0'), 'count negative control failed')
            require(not current_frame(cached, 2, '@initial-0', stamp), 'cached freshness accepted')
            generation = ready['generation']
            command('crash', generation-1)
            event('rejected')
            require(request(ready['api'])[0] == 200, 'stale control affected service')
            # Actual external child death, no recovery command and no keys sent to TUI.
            started = time.monotonic()
            phase_boundaries.append(('crash', started))
            engine_pid = ready['enginePid']
            pidfd = os.pidfd_open(engine_pid)
            try:
                require(Path(f'/proc/{engine_pid}/exe').resolve() == args.engine,
                        'reported PID executable mismatch')
                parent = re.search(r'^PPid:\s+(\d+)$',
                                   Path(f'/proc/{engine_pid}/status').read_text(), re.M)
                require(parent and int(parent[1]) == server.pid, 'engine not owned by supervisor')
                signal.pidfd_send_signal(pidfd, signal.SIGKILL)
            finally:
                os.close(pidfd)
            event('recovering')
            require(request(ready['api'])[0] == 503, 'outage negative control failed')
            wait_frame('crash-outage', lambda text: bool(re.search(r'\b(Stale|Unavailable)\b', text)))
            recovered = event('recovered')
            require(recovered['generation'] > generation and recovered['enginePid'] != ready['enginePid'],
                    'no new engine identity')
            stamp = freshness('crash-recovered', 2, '@initial-0', stamp)
            summary['crashRecoverySeconds'] = time.monotonic()-started
            generation = recovered['generation']
            phase_boundaries.append(('activation', time.monotonic()))
            command('activate', generation, engine=str(args.engine), snapshot=str(wd/'candidate.json'))
            event('activating')
            wait_frame('activation-outage', lambda text: bool(re.search(r'\b(Stale|Unavailable)\b', text)))
            activated = event('activated')
            require(activated['generation'] > generation, 'activation generation unchanged')
            stamp = freshness('activated', 5, '@candidate-0', stamp)
            phase_boundaries.append(('rollback', time.monotonic()))
            command('activate', activated['generation'], engine=str(args.engine), snapshot=str(wd/'invalid.json'))
            event('activating')
            wait_frame('rollback-outage', lambda text: bool(re.search(r'\b(Stale|Unavailable)\b', text)))
            event('rollback')
            restored = event('rolled_back')
            stamp = freshness('rolled-back', 5, '@candidate-0', stamp)
            require(restored['generation'] > activated['generation'], 'rollback generation unchanged')
            for transition in (recovered, activated, restored):
                require(all(transition[k] == v for k, v in identity.items()), 'worker identity changed')
                require(transition['api'] == ready['api'], 'client endpoint changed')
            require(len({ready['enginePid'], recovered['enginePid'], activated['enginePid'],
                         restored['enginePid']}) == 4, 'engine PID transition missing')
            stop.set()
            worker_thread.join(timeout=2)
            require(not worker_thread.is_alive(), 'observer failed to stop')
            phase_boundaries.append(('end', time.monotonic()))
            for (phase, start), (_, end) in zip(phase_boundaries, phase_boundaries[1:]):
                require(any(start <= instant < end for instant, _ in probes),
                        'no worker samples for phase ' + phase)
            require(probes and all(ok for _, ok in probes), 'owned listener continuity failure')
            require(max((b[0]-a[0] for a, b in zip(probes, probes[1:])), default=0) < 1,
                    'worker probe sampling gap exceeded one second')
            summary.update(tuiPid=tui_pid, worker=identity, workerProbeCount=len(probes),
                           workerProbeFailures=0, workerMaxProbeGapSeconds=max(
                               (b[0]-a[0] for a, b in zip(probes, probes[1:])), default=0), negativeControls=['cached timestamp', 'wrong count/identity',
                           'unauthenticated read', 'mutation denial', 'stale control', 'HTTP outage'],
                           events=observed)
            stop.set()
            worker_thread.join(timeout=2)
            command('shutdown', restored['generation'])
            event('shutdown')
            require(server.wait(timeout=8) == 0, 'supervisor shutdown failed')
            for owned_pid in (restored['enginePid'], ready['workerPid']):
                require(not Path(f'/proc/{owned_pid}').exists(), 'owned child survived shutdown')
            summary['ownedChildrenExited'] = True
            reader.join(timeout=2)
            require(not reader.is_alive() and not errors, 'event reader failed')
            summary['result'] = 'Verified'
    finally:
        stop.set()
        if worker_thread:
            worker_thread.join(timeout=2)
        if tmux_started:
            tm('kill-server', check=False)
        if server:
            if server.poll() is None:
                server.stdin.close()
                try:
                    server.wait(timeout=10)
                except sp.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=5)
            stderr = safe(server.stderr.read())
            (args.output/'supervisor-stderr.txt').write_text(stderr)
        if errors:
            summary['result'] = 'Failed'
        summary['readerErrors'] = errors
        (args.output/'summary.json').write_text(safe(json.dumps(summary, indent=2)) + '\n')
    print(json.dumps({'result': summary['result'], 'evidence': str(args.output), 'tuiPid': tui_pid}))


if __name__ == '__main__':
    main()
