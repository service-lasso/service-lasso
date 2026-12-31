"""Run one generated native build under a suspended-start owned Windows Job."""
import hashlib
from pathlib import Path
import subprocess
import tempfile


class BuildFailure(ValueError):
    def __init__(self, disposition):
        super().__init__("owned build failed")
        self.disposition = disposition


def run(argv, *, cwd, env, timeout, limit=32 * 1024 * 1024, capture_stderr=False):
    # Lazy imports let sequencing controls run on non-Windows hosts.
    from windows_owned_job import OwnedJob
    from windows_process_handles import Held
    executable = Path(argv[0])
    if not executable.is_absolute() or not executable.is_file():
        raise BuildFailure("no-job-created")
    with executable.open("rb") as stream:
        image_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    job = owner = None
    disposition = "unknown"
    failure = None
    output = None
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        try:
            job = OwnedJob(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                           stdout=stdout, stderr=stderr)
            owner = Held(job.process.pid, executable, image_sha)
            code = job.process.wait(timeout=timeout)
            job.wait_empty([owner], 30)
            job.close(); job = None
            disposition = "verified-job-empty"
            if code != 0:
                raise ValueError("owned build exit")
            stdout.seek(0); stderr.seek(0)
            out, err = stdout.read(limit + 1), stderr.read(limit + 1)
            if len(out) > limit or len(err) > limit:
                raise ValueError("owned build output size")
            output = (out, err) if capture_stderr else out
        except BaseException:
            failure = True
            if job is not None:
                try:
                    job.abort([owner] if owner is not None else [])
                    disposition = "forced-job-cleanup"
                except BaseException:
                    disposition = "unknown"
        finally:
            if owner is not None:
                try:
                    owner.close()
                except BaseException:
                    disposition = "unknown"
                    failure = True
    if failure:
        raise BuildFailure(disposition) from None
    return output
