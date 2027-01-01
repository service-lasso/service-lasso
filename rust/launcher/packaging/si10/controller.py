"""SI-10 generated-host proof draft. Do not execute before exact review."""
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile
import time

import artifacts
import cache
import containment
import context
import data_marker
import network
import setup


def digest(path):
    with Path(path).open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def identity(path):
    info = Path(path).stat()
    return info.st_dev, info.st_ino


def execute(source, fixture, root, zip_bytes, host, target, build_record):
    home = setup.prepare(source, fixture, root, zip_bytes, host, target, build_record)
    executable = home/'service-lasso'
    env = {'HOME':str(home), 'TMPDIR':str(home/'tmp'), 'PATH':'', 'TERM':'xterm-256color'}
    sys.path.insert(0, str(Path(source)/'rust/acceptance'))
    from installed_recovery import children
    import owner
    import cli
    import terminal
    images = dict(host['core']['images'], fixture=digest(fixture))
    service_path = home/'services/demo/service.json'
    service_identity = (identity(service_path), digest(service_path))

    stage = ['initialization']
    marker = [None]
    def proof(gate):
        init = subprocess.run([str(executable), 'init-fresh-operator-cache'], cwd=home, env=env,
                              input=b'', stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20,
                              preexec_fn=network.drop_exec_privileges)
        if init.returncode:
            raise ValueError('initialization_unavailable')
        work_identity = identity(home/'workspace')
        initial_context = context.BoundContext()
        stage[0] = 'first-owner'
        first = owner.OwnedRuntime(executable, home, env, images, initial_context)
        first_completed = False
        try:
            first_data = first.start()
            stage[0] = 'first-data'
            marker[0] = data_marker.DataMarker(home, first_data)
            stage[0] = 'first-cli'
            cli.list_demo(executable, home, env, first.api, first.env['SERVICE_LASSO_API_TOKEN'],
                          images['service-lasso'], host['cli']['images']['service-lassoctl'],
                          children, initial_context.matches)
            stage[0] = 'first-tui'
            terminal.show_service(executable, home, dict(env, SERVICE_LASSO_API_TOKEN=first.env['SERVICE_LASSO_API_TOKEN']),
                                  first.api, images['service-lasso'], host['tui']['images']['service-lasso-tui-rs'],
                                  children, initial_context.matches)
            stage[0] = 'first-cache'
            first_cache = cache.capture(home, target, host)
            marker[0].verify()
            first_completed = True
        finally:
            if first_completed:
                stage[0] = 'first-exit'
            first.close()
        stage[0] = 'first-reap'
        gate('first')
        stage[0] = 'first-data'
        marker[0].verify()
        stage[0] = 'network-isolation'
        network.enter_loopback_only()
        offline_context = context.BoundContext()
        if (offline_context.uid != initial_context.uid or
                offline_context.mount != initial_context.mount or
                offline_context.root != initial_context.root or
                offline_context.net == initial_context.net):
            raise ValueError('namespace_binding_unavailable')
        stage[0] = 'second-owner'
        second = owner.OwnedRuntime(executable, home, env, images, offline_context)
        second_completed = False
        try:
            second_data = second.start()
            stage[0] = 'second-data'
            marker[0].verify()
            if (first_data != second_data or identity(home/'workspace') != work_identity or
                    (identity(service_path), digest(service_path)) != service_identity):
                raise ValueError('data_identity_changed')
            stage[0] = 'second-cli'
            cli.list_demo(executable, home, env, second.api, second.env['SERVICE_LASSO_API_TOKEN'],
                          images['service-lasso'], host['cli']['images']['service-lassoctl'],
                          children, offline_context.matches)
            stage[0] = 'second-tui'
            terminal.show_service(executable, home, dict(env, SERVICE_LASSO_API_TOKEN=second.env['SERVICE_LASSO_API_TOKEN']),
                                  second.api, images['service-lasso'], host['tui']['images']['service-lasso-tui-rs'],
                                  children, offline_context.matches)
            stage[0] = 'second-cache'
            if cache.capture(home, target, host) != first_cache:
                raise ValueError('cache_identity_changed')
            marker[0].verify()
            second_completed = True
        finally:
            if second_completed:
                stage[0] = 'second-exit'
            second.close()
        stage[0] = 'second-reap'
        gate('second')
        stage[0] = 'second-data'
        marker[0].verify()
        return {'schema':'service-lasso.si10.v1', 'qualified':False, 'outcome':'observed',
                'source':setup.REVISION, 'target':target, 'run':'52934067963',
                'job':host['job'], 'artifact':host['artifact'], 'artifactDigest':host['digest'],
                'coreArchive':host['core']['archive'], 'coreImages':host['core']['images'],
                'cliArchive':host['cli']['archive'], 'cliImages':host['cli']['images'],
                'tuiArchive':host['tui']['archive'], 'tuiImages':host['tui']['images'],
                'fixtureImage':images['fixture'], 'cli':'published-node', 'tui':'rust',
                'acquisition':'connected', 'reuse':'connected-loopback-only',
                'terminalRender':True, 'terminalExit':True, 'sameWorkspaceAndService':True,
                'firstTreeReaped':True, 'secondTreeReaped':True}

    def phase(gate):
        try:
            return proof(gate)
        except BaseException:
            return {'schema':'service-lasso.si10.v1', 'qualified':False, 'target':target,
                    'outcome':'unavailable', 'stage':stage[0], 'cleanup':'unverified'}
        finally:
            if marker[0] is not None:
                marker[0].close()

    return containment.run_init(phase, timeout=240)
