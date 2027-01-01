"""Owned runtime fixture helpers; unexecuted pending full SI-10 review."""
import hashlib
import http.client
import json
import os
import secrets
import select
import signal
import subprocess
from pathlib import Path
from urllib.parse import urlsplit

from installed_recovery import Custody, children, worker
from installed_rust import ready
from network import drop_exec_privileges


def request(api, token, path, body=None):
    origin = urlsplit(api)
    if origin.hostname != '127.0.0.1' or origin.scheme != 'http' or not origin.port:
        raise ValueError('owner_origin')
    conn = http.client.HTTPConnection(origin.hostname, origin.port, timeout=5)
    headers = {'x-service-lasso-admin-token': token}
    payload = None
    if body is not None:
        headers['content-type'] = 'application/json'
        payload = json.dumps(body).encode()
    try:
        conn.request('GET' if body is None else 'POST', path, payload, headers)
        response = conn.getresponse()
        raw = response.read(1_000_001)
        if response.status != 200 or len(raw) > 1_000_000:
            raise ValueError('owner_response')
        return json.loads(raw)
    finally:
        conn.close()


def lifecycle(home):
    path = Path(home) / 'workspace/.service-lasso/native-state/state.json'
    data = json.loads(path.read_bytes())
    return data['documents']['lifecycle-v1']['data_paths']['demo']


class OwnedRuntime:
    def __init__(self, executable, home, base_env, images, context):
        self.executable, self.home = executable, home
        self.env = dict(base_env, SERVICE_LASSO_API_TOKEN=secrets.token_hex(32),
                        LASSO_OBSERVER_TOKEN=secrets.token_hex(32),
                        LASSO_MCP_READ_TOKEN=secrets.token_hex(32))
        self.images, self.context = images, context
        self.process = self.api = self.custody = None
        self.observed_exits_verified = False
        self.complete_tree = False
        self.known_tree = None

    def start(self):
        self.custody = Custody(timeout=20)
        self.process = subprocess.Popen([str(self.executable), 'serve', '--noautostart'],
                                        cwd=self.home, env=self.env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                        start_new_session=True, preexec_fn=drop_exec_privileges)
        self.custody.hold(self.process.pid, 'owner', self.images['service-lasso'])
        self.api, _, event = ready(self.process)
        if not self.context.matches(self.process.pid):
            raise ValueError('owner_context')
        result = request(self.api, self.env['SERVICE_LASSO_API_TOKEN'],
                         '/api/services/demo/start', {'confirm': True})
        service = result['state']['pid']
        if type(service) is not int or service <= 1:
            raise ValueError('service_identity')
        worker(self.process, event, self.images, self.custody, service)
        # Observe every currently known process in the same network/filesystem view.
        gateways = children(self.process.pid)
        if len(gateways) != 1:
            raise ValueError('owner_tree')
        gateway = next(iter(gateways))
        descendants = children(gateway)
        worker_pid = event['pid']
        if worker_pid not in descendants or len(descendants) != 2:
            raise ValueError('owner_tree')
        custodian = next(iter(descendants - {worker_pid}))
        if (children(custodian) != {service} or children(service) or children(worker_pid) or
                not all(self.context.matches(pid) for pid in (gateway, worker_pid, custodian, service))):
            raise ValueError('owner_tree_context')
        roles = {'owner':(self.process.pid, 'service-lasso'), 'gateway':(gateway, 'lasso-gateway'),
                 'worker':(worker_pid, 'lasso-api'), 'custodian':(custodian, 'lasso-process-custodian'),
                 'service':(service, 'fixture')}
        if set(self.custody.handles) != set(roles):
            raise ValueError('owner_custody_incomplete')
        for role, (pid, image_name) in roles.items():
            if select.select([self.custody.handles[role]], [], [], 0)[0]:
                raise ValueError('owner_identity_exited')
            with open(f'/proc/{pid}/exe', 'rb') as image:
                if hashlib.file_digest(image, 'sha256').hexdigest() != self.images[image_name]:
                    raise ValueError('owner_image_changed')
            if not self.context.matches(pid):
                raise ValueError('owner_context_changed')
        self.known_tree = {self.process.pid: {gateway}, gateway: {worker_pid, custodian},
                           worker_pid: set(), custodian: {service}, service: set()}
        if (any(select.select([fd], [], [], 0)[0] for fd in self.custody.handles.values()) or
                any(children(pid) != expected for pid, expected in self.known_tree.items())):
            raise ValueError('owner_tree_changed')
        self.complete_tree = True
        return lifecycle(self.home)

    def close(self):
        if self.process is None:
            return
        clean = False
        try:
            if not self.complete_tree or any(children(pid) != expected for pid, expected in self.known_tree.items()):
                raise ValueError('owner_tree_changed')
            self.process.stdin.close()
            clean = self.process.wait(timeout=25) == 0
        finally:
            try:
                if self.process.poll() is None:
                    os.killpg(self.process.pid, signal.SIGKILL)
                    self.process.wait(timeout=10)
                # Holds are authoritative only for the observed generated tree.
                # An exception or partial start never sets exit_verified.
                if self.custody is not None:
                    self.custody.__exit__(None, None, None)
                    self.observed_exits_verified = clean and self.complete_tree
            finally:
                if self.process.stdout:
                    self.process.stdout.close()
        # This result covers observed processes only. The orchestrator must
        # additionally complete its PID-namespace ECHILD gate before restart.
        if not self.observed_exits_verified:
            raise ValueError('observed_owner_exit_unverified')
