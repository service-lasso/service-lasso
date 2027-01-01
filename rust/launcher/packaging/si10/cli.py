"""Bounded published Node CLI observation, unexecuted pending full review."""
import json
import os
import select
import signal
import subprocess
import time

from network import drop_exec_privileges
from terminal import actual_image, child_still_bound


def bounded_output(process, timeout):
    streams = {process.stdout.fileno(): bytearray(), process.stderr.fileno(): bytearray()}
    active = set(streams)
    deadline = time.monotonic() + timeout
    while active:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError('cli_output_timeout')
        ready, _, _ = select.select(list(active), [], [], remaining)
        if not ready:
            raise TimeoutError('cli_output_timeout')
        for fd in ready:
            chunk = os.read(fd, 65536)
            if not chunk:
                active.remove(fd)
                continue
            streams[fd].extend(chunk)
            if len(streams[fd]) > 1_000_000:
                raise ValueError('cli_output_limit')
    process.wait(timeout=max(.01, deadline - time.monotonic()))
    return bytes(streams[process.stdout.fileno()]), bytes(streams[process.stderr.fileno()])


def list_demo(launcher, home, env, api, token, expected_launcher, expected_cli,
              children, same_context):
    process = subprocess.Popen([str(launcher), 'cli', '--core-url', api,
                                'service', 'list', '--json'], cwd=home,
                               env=dict(env, SERVICE_LASSO_CORE_TOKEN=token),
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, start_new_session=True,
                               preexec_fn=drop_exec_privileges)
    held = None
    try:
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise ValueError('cli_identity_unavailable')
            if select.select([process.stdout, process.stderr], [], [], 0)[0]:
                raise ValueError('cli_output_before_binding')
            owned = children(process.pid)
            if len(owned) == 1:
                child = next(iter(owned))
                try:
                    held = os.pidfd_open(child)
                    if child_still_bound(process.pid, child, child, held,
                                         expected_launcher, expected_cli, children, same_context):
                        if select.select([process.stdout, process.stderr], [], [], 0)[0]:
                            raise ValueError('cli_output_before_binding')
                        break
                except (OSError, ValueError):
                    pass
                if held is not None:
                    os.close(held)
                    held = None
            time.sleep(.005)
        else:
            raise ValueError('cli_identity_unavailable')
        stdout, stderr = bounded_output(process, timeout=20)
        if (process.returncode != 0 or len(stdout) > 1_000_000 or len(stderr) > 1_000_000 or
                token.encode() in stdout or token.encode() in stderr or
                held is None or not select.select([held], [], [], 10)[0]):
            raise ValueError('cli_result_unavailable')
        value = json.loads(stdout)
        # Match a whole JSON identifier, not a substring in diagnostic text.
        def contains_demo(item):
            if isinstance(item, dict):
                return item.get('id') == 'demo' or any(contains_demo(v) for v in item.values())
            if isinstance(item, list):
                return any(contains_demo(v) for v in item)
            return False
        if not contains_demo(value):
            raise ValueError('cli_service_missing')
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=10)
        if held is not None:
            try:
                if not select.select([held], [], [], 0)[0]:
                    signal.pidfd_send_signal(held, signal.SIGKILL)
                    select.select([held], [], [], 10)
            finally:
                os.close(held)
        process.stdout.close()
        process.stderr.close()
