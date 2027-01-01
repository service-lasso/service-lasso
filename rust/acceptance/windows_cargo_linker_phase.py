"""Run one generated Cargo phase with an optional phase-only linker witness."""
import subprocess
import time

from windows_cargo_linker_capture import Capture
from windows_cargo_linker_witness import PhaseWitness, release
from windows_job_deadline import remaining


def run(argv, *, cwd, env, timeout, job_factory, bind, expected=None, limit=32 * 1024 * 1024, diagnostic=None):
    """Return bounded private output and witness state only after verified exit.

    A failed observation never prevents disposal of the owned Job. An empty
    witness means unavailable, not proof that no linker executed.
    """
    observer = None
    job = None
    bound = None
    candidates = []
    settled = False
    observer_failed = False
    deadline = time.monotonic() + timeout
    result = None
    capture = None
    primary = cleanup_error = None
    disposition = 'unknown'
    stage = 'spawn'
    try:
            def before_spawn(raw_job):
                nonlocal observer
                observer = PhaseWitness(raw_job, *expected)
                return observer
            kwargs = dict(before_resume=bind, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if expected is not None:
                kwargs['before_spawn'] = before_spawn
            job = job_factory(argv, **kwargs)
            bound = job.bound
            stage = 'capture-start'
            capture = Capture((job.process.stdout, job.process.stderr), limit)
            capture.start()
            stage = 'root-wait'
            code = job.process.wait(timeout=remaining(deadline, time.monotonic))
            if observer is not None:
                stage = 'observer-settle'
                settled = True
                try: candidates = observer.settle()
                except BaseException:
                    observer_failed = True
                    raise
            stage = 'job-empty'
            job.wait_empty([bound, *candidates], remaining(deadline, time.monotonic))
            remaining(deadline, time.monotonic)
            stage = 'job-close'
            job.close()
            job = None
            disposition = 'verified-job-empty'
            remaining(deadline, time.monotonic)
            stage = 'exit-status'
            if code != 0:
                raise ValueError('cargo phase unavailable')
            stage = 'output'
            out, err = capture.finish(deadline, time.monotonic)
            remaining(deadline, time.monotonic)
            result = out, err, bool(candidates)
            stage = 'handle-close'
    except BaseException as error:
            primary = error
            if job is not None:
                # Close the handoff first, then abort even if observation fails.
                if observer is not None and not settled:
                    try:
                        candidates = observer.settle()
                        settled = True
                    except BaseException as cleanup:
                        cleanup_error = cleanup
                        observer_failed = True
                try:
                    job.abort(([bound] if bound is not None else []) + candidates)
                    job = None
                    disposition = 'abort-verified'
                except BaseException as cleanup:
                    if cleanup_error is None: cleanup_error = cleanup
            if capture is not None:
                try:
                    capture.finish(time.monotonic() + 15, time.monotonic)
                except BaseException as cleanup:
                    if cleanup_error is None: cleanup_error = cleanup
    finally:
        try:
            release(candidates)
        except BaseException as cleanup:
            if cleanup_error is None: cleanup_error = cleanup
        if bound is not None:
            try: bound.close()
            except BaseException as cleanup:
                if cleanup_error is None: cleanup_error = cleanup
    if diagnostic is not None:
        diagnostic['disposition'] = 'unknown' if cleanup_error is not None or observer_failed else disposition
        diagnostic['stage'] = stage
    if primary is not None:
        if cleanup_error is not None: raise primary from cleanup_error
        raise primary
    if cleanup_error is not None: raise cleanup_error
    remaining(deadline, time.monotonic)
    return result
