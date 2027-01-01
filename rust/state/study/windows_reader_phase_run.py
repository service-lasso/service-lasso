"""Generated-only prior reader phase observation; no existing workspace selected."""
from contextlib import ExitStack
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

from prior_reader import PHASES, READERS, seed, shape
from windows_reader_stderr_capture import Capture
import windows_reader_phase_policy as policy


def inspect(image, root, environment, job_factory, remaining, settle):
    deadline = time.monotonic() + 30
    job = None; capture = None; captured = False; forced = False; error = None; cleanup = None
    values = None
    try:
        job = job_factory([str(image.path), str(root), 'inspect'], before_resume=image.bind_process,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          env=environment, cwd=root.parent)
        capture = Capture([job.process.stdout, job.process.stderr], 4096)
        capture.start()
        code = job.process.wait(timeout=remaining(deadline))
        job.wait_empty_until([job.bound], deadline)
        image.verify()
        stdout, stderr = capture.finish(deadline, time.monotonic)
        captured = True
        remaining(deadline)
        values = (code, stdout, stderr)
    except BaseException as exc:
        error = exc
    finally:
        if job is not None:
            original_abort = job.abort
            def abort(*args, **kwargs):
                nonlocal forced
                forced = True
                return original_abort(*args, **kwargs)
            job.abort = abort
            try: settle(job, [job.bound], (lambda: remaining(deadline)) if values is not None else None)
            except BaseException as exc: cleanup = exc
            finally: job.abort = original_abort
        if capture is not None and not captured:
            try: capture.finish(deadline, time.monotonic)
            except BaseException as exc:
                if cleanup is None: cleanup = exc
        elif capture is None and job is not None:
            for stream in (job.process.stdout, job.process.stderr):
                try: stream.close()
                except BaseException as exc:
                    if cleanup is None: cleanup = exc
    if error is not None:
        if cleanup is not None: raise error from cleanup
        raise error
    if cleanup is not None: raise cleanup
    if forced or values is None: raise ValueError('reader cleanup unavailable')
    remaining(deadline)
    return values


def run(scratch, current, current_digest, prior, prior_digest, source, *, image_factory, chain_factory,
        snapshotter, creator, job_factory, remaining, settle):
    scratch, current, prior = Path(scratch), Path(current), Path(prior)
    if (source not in READERS or not scratch.is_absolute() or not current.is_absolute()
            or not prior.is_absolute() or not scratch.is_dir()):
        raise ValueError('reader phase unavailable')
    machine = platform.machine().lower()
    if machine not in ('amd64', 'x86_64', 'arm64', 'aarch64'):
        raise ValueError('reader phase unavailable')
    parent = Path(tempfile.mkdtemp(prefix='rl5-reader-phases-', dir=scratch)).resolve()
    environment = {key: os.environ[key] for key in ('SystemRoot',) if key in os.environ}
    environment.update(PATH='', TEMP=str(parent), TMP=str(parent))
    results = []
    with ExitStack() as stack:
        held_parent = stack.enter_context(chain_factory(parent))
        current_image = image_factory(current, current_digest, machine); stack.callback(current_image.close)
        prior_image = image_factory(prior, prior_digest, machine); stack.callback(prior_image.close)
        for phase in PHASES:
            root = parent / phase
            creator(current_image, root, environment)
            held_parent.verify()
            with chain_factory(root) as held_root:
                seed(root); shape(root, phase)
                held_parent.verify(); held_root.verify()
                before = snapshotter(root)
                held_root.verify(); prior_image.verify()
                code, stdout, stderr = inspect(prior_image, root, environment, job_factory, remaining, settle)
                result = policy.response(phase, code, stdout, stderr)
                held_root.verify(); held_parent.verify()
                after = snapshotter(root)
                policy.snapshots(phase, before, after)
                held_root.verify(); held_parent.verify(); prior_image.verify(); current_image.verify()
                results.append({'phase':phase, 'outcome':result, 'snapshot':'matched'})
        held_parent.verify(); current_image.verify(); prior_image.verify()
    return {'schema':'service-lasso.reader-windows-phases.v1', 'qualified':False,
            'sourceBinding':'unverified', 'outcome':'matched',
            'fixture':'retained', 'phases':results}
