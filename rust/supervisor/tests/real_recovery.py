#!/usr/bin/env python3
"""SPEC-2194 R2 direct native process proof; only supplied disposable binaries."""
import argparse
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import queue
import signal
import socket
import subprocess
import tempfile
import threading
import time

if not __debug__:
    raise RuntimeError('native acceptance checks require Python assertions enabled')

TOKEN = 'synthetic-supervisor-client-only'


def http(api, path='/api/operator/v2/services', token=TOKEN, method='GET'):
    connection = HTTPConnection(api.removeprefix('http://'), timeout=2)
    try:
        connection.request(method, path, headers={'x-service-lasso-admin-token': token})
        response = connection.getresponse()
        return response.status, json.loads(response.read())
    finally:
        connection.close()


def identity(address):
    host, port = address.split(':')
    with socket.create_connection((host, int(port)), timeout=1) as stream:
        stream.settimeout(1)
        data = b''
        while not data.endswith(b'\n'):
            part = stream.recv(1024)
            assert part, 'identity EOF'
            data += part
        return data.decode().strip()


def gone(address):
    host, port = address.split(':')
    with socket.socket() as stream:
        stream.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        stream.bind((host, int(port)))


class Session:
    def __init__(self, supervisor, engine, snapshot, delay_ms=300):
        env = dict(os.environ, LASSO_PROTOTYPE_TOKEN=TOKEN,
                   SERVICE_LASSO_API_TOKEN='must-not-leak', LASSO_RECOVERY_DELAY_MS=str(delay_ms))
        self.child = subprocess.Popen([supervisor, 'recover', engine, str(snapshot)],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.PIPE, text=True, env=env)
        self.events = queue.Queue()
        self.history = []
        def reader():
            for line in self.child.stdout:
                self.events.put(json.loads(line))
            self.events.put(None)
        self.reader = threading.Thread(target=reader, daemon=True)
        self.reader.start()
        self.current = self.event('ready')

    def event(self, name, timeout=8):
        until = time.monotonic() + timeout
        while True:
            event = self.events.get(timeout=max(.01, until-time.monotonic()))
            assert event is not None, f'early EOF waiting {name}'
            self.history.append(event)
            if event['event'] == name:
                self.current = event
                return event
            assert time.monotonic() < until, (name, self.history)

    def command(self, action, generation=None, **values):
        value = dict(action=action, generation=self.current['generation'] if generation is None else generation, **values)
        self.child.stdin.write(json.dumps(value)+'\n')
        self.child.stdin.flush()

    def close(self):
        if self.child.poll() is None:
            self.child.stdin.close()
            try:
                assert self.child.wait(timeout=6) == 0, self.child.stderr.read()
            except BaseException:
                self.child.kill()
                self.child.wait()
                raise
        self.reader.join(timeout=2)


def snapshot(path, names):
    path.write_text(json.dumps(dict(schemaVersion='service-lasso-rust-snapshot.v1',
                    services=[dict(id=name, name=name) for name in names], platform='linux', arch='x64')))


def contains(api, name, count):
    status, value = http(api)
    assert status == 200, (status, value)
    text = json.dumps(value)
    assert name in text, text
    # Independent data evidence comes from returned rows, not only health readiness.
    assert len(value['data']['rows']) == count, value


def kill_owned_engine(session, engine):
    if os.name == 'nt':
        # Windows tests the runtime's retained Child-handle kill path. The Linux
        # driver below separately proves external, uncommanded death detection.
        session.command('crash')
        return 'owned-handle-crash-control'
    pid = session.current['enginePid']
    descriptor = os.pidfd_open(pid)
    try:
        assert Path(os.readlink(f'/proc/{pid}/exe')).resolve() == Path(engine).resolve()
        status = Path(f'/proc/{pid}/status').read_text()
        parent = next(line for line in status.splitlines() if line.startswith('PPid:'))
        assert int(parent.split()[1]) == session.child.pid, 'foreign engine parent'
        signal.pidfd_send_signal(descriptor, signal.SIGKILL)
    finally:
        os.close(descriptor)
    return 'external-validated-pidfd-kill'


def proof(supervisor, engine):
    with tempfile.TemporaryDirectory(prefix='lasso-2196-') as root:
        root = Path(root)
        alpha, beta, bad = [root/name for name in ('alpha.json','beta.json','bad.json')]
        snapshot(alpha, ['alpha'])
        snapshot(beta, ['beta','beta-two'])
        bad.write_text('{not-json')
        s = Session(supervisor, engine, alpha)
        first = s.current
        api = first['api']
        service_address = first['workerAddress']
        service_identity = first['workerIdentity']
        errors, observations = [], []
        stop = threading.Event()
        def observer():
            while not stop.is_set():
                try:
                    assert identity(service_address) == service_identity
                    observations.append(time.monotonic())
                except BaseException as error:
                    errors.append(str(error))
                    return
                stop.wait(.005)
        observer_thread = threading.Thread(target=observer)
        observer_thread.start()
        try:
            contains(api,'alpha',1)
            assert http(api,token='wrong')[0] == 401
            assert http(api,method='POST')[0] == 405
            assert http(api,path='//example.invalid/')[0] == 405
            assert http(api,path='/api/operator/v2/unknown')[0] == 404
            assert http(api,path='/__lasso/health')[1] == dict(generation=first['generation'],pid=first['enginePid'],ready=True)
            # A partial client cannot retain the stable endpoint indefinitely.
            host,port=api.removeprefix('http://').split(':')
            with socket.create_connection((host,int(port))) as partial:
                partial.sendall(b'GET /')
                began=time.monotonic()
                contains(api,'alpha',1)
                assert time.monotonic()-began<1.5
            kill_owned_engine(s, engine)
            s.event('recovering')
            assert http(api)[0] == 503
            second=s.event('recovered')
            assert second['generation']>first['generation'] and second['enginePid']!=first['enginePid']
            contains(api,'alpha',1)
            # Stale real mutation rejected before forwarding or killing current child.
            s.command('crash',generation=first['generation'])
            rejected=s.event('rejected')
            assert rejected['enginePid']==second['enginePid']
            contains(api,'alpha',1)
            s.command('activate',engine=engine,snapshot=str(beta))
            s.event('activating')
            assert http(api)[0] == 503
            activated=s.event('activated')
            contains(api,'beta',2)
            s.command('activate',engine=engine,snapshot=str(bad))
            s.event('rollback')
            assert http(api)[0] == 503
            rolled=s.event('rolled_back')
            assert rolled['generation']>activated['generation']
            contains(api,'beta',2)
            # Rollback must retain immediately prior beta rather than original alpha.
            assert 'alpha' not in json.dumps(http(api)[1])
            s.command('activate',engine=supervisor,snapshot=str(alpha))
            s.event('rollback')
            rolled=s.event('rolled_back')
            contains(api,'beta',2)
            assert rolled['workerPid']==first['workerPid'] and rolled['workerIdentity']==service_identity
            stop.set()
            observer_thread.join(timeout=2)
            s.command('shutdown')
            s.event('shutdown')
            assert s.child.wait(timeout=5)==0
        finally:
            stop.set()
            observer_thread.join(timeout=2)
            s.close()
        assert observations and not errors, errors
        gone(api.removeprefix('http://'))
        gone(service_address)
        print(json.dumps(dict(proof='kill-activation-rollback',killMode='owned-handle-control' if os.name == 'nt' else 'external-validated-pidfd',host=os.name,observations=len(observations),events=[e['event'] for e in s.history])))

        # Failed restarts have their own consecutive budget, not only frequency.
        volatile=root/'volatile.json'
        snapshot(volatile,['volatile'])
        s=Session(supervisor,engine,volatile,delay_ms=3500)
        first=s.current
        try:
            volatile.unlink()
            began=time.monotonic()
            kill_owned_engine(s, engine)
            exhausted=s.event('exhausted',timeout=18)
            assert 10 < time.monotonic()-began < 18, 'consecutive budget must survive rolling-window expiry'
            assert exhausted['enginePid'] is None
            assert http(exhausted['api'])[0]==503
            assert identity(exhausted['workerAddress'])==first['workerIdentity']
            assert len([e for e in s.history if e['event']=='retrying'])==3
            time.sleep(.25)
            assert s.events.empty(), 'automatic attempts continued after exhaustion'
            s.command('activate',engine=engine,snapshot=str(alpha))
            s.event('rejected')
            s.command('shutdown')
            s.event('shutdown')
            assert s.child.wait(timeout=5)==0
        finally:
            s.close()
        print(json.dumps(dict(proof='failed-restart-exhaustion',events=[e['event'] for e in s.history])))

        # A failed fallback must fail closed; normal EOF still tears down both children.
        volatile=root/'volatile.json'
        snapshot(volatile,['volatile'])
        s=Session(supervisor,engine,volatile)
        first=s.current
        try:
            volatile.unlink()
            s.command('activate',engine=engine,snapshot=str(bad))
            exhausted=s.event('exhausted')
            assert any(e['event']=='rollback' for e in s.history)
            assert exhausted['enginePid'] is None and http(exhausted['api'])[0]==503
            assert identity(first['workerAddress'])==first['workerIdentity']
        finally:
            s.close()
        gone(first['api'].removeprefix('http://'))
        gone(first['workerAddress'])
        print(json.dumps(dict(proof='failed-fallback-and-control-EOF',events=[e['event'] for e in s.history])))

        # Independent unrelated process remains responsive through the entire run.
        unrelated=subprocess.Popen([supervisor,'worker'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
        try:
            line=unrelated.stdout.readline().split()
            s=Session(supervisor,engine,alpha)
            first=s.current
            s.close()
            gone(first['api'].removeprefix('http://'))
            gone(first['workerAddress'])
            assert identity(line[1])==line[2]
            assert unrelated.poll() is None
        finally:
            unrelated.stdin.close()
            assert unrelated.wait(timeout=5)==0
        print(json.dumps(dict(proof='healthy-EOF-and-unrelated-safety',passed=True)))


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('supervisor')
    parser.add_argument('engine')
    args=parser.parse_args()
    supervisor_path, engine_path = Path(args.supervisor), Path(args.engine)
    if os.name == 'nt':
        supervisor_path = supervisor_path.with_suffix('.exe')
        engine_path = engine_path.with_suffix('.exe')
    proof(str(supervisor_path.resolve()),str(engine_path.resolve()))
