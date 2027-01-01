"""Generated create-only fixture comparison; never selects an existing workspace.

Requires the reviewed exact-source build workflow and an exclusive ephemeral
runner with no unmanaged fixture or image writers. Native execution is disabled
until the complete workflow and controller receive separate review.
"""
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

from prior_reader import READERS
from windows_reader_cleanup import settle
from windows_reader_fixture_compare import equal
from windows_reader_image import HeldImage
from windows_reader_job import OwnedJob, remaining
from windows_snapshot import HeldChain, snapshot

CURRENT = '422a0623f5d19770cecbb1a109f4c0eb5d287edb'

def created(image, root, environment):
    """Create exactly one new workspace with a held binary and full Job exit."""
    if root.exists(): raise ValueError('fixture unavailable')
    job = None
    observed = False
    deadline = time.monotonic() + 30
    try:
        job = OwnedJob([str(image.path), str(root), 'create'], before_resume=image.bind_process,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       env=environment, cwd=root.parent)
        if job.process.wait(timeout=remaining(deadline)) != 0:
            raise ValueError('fixture unavailable')
        job.wait_empty_until([job.bound], deadline)
        image.verify()
        remaining(deadline)
        observed = True
    finally:
        if job is not None:
            settle(job, [job.bound], (lambda: remaining(deadline)) if observed else None)
    remaining(deadline)


def compare(scratch, current, current_digest, prior, prior_digest, source):
    scratch, current, prior = Path(scratch), Path(current), Path(prior)
    if (source not in READERS or not scratch.is_absolute() or not current.is_absolute()
            or not prior.is_absolute() or not scratch.is_dir()):
        raise ValueError('fixture unavailable')
    machine = platform.machine().lower()
    if machine not in ('amd64','x86_64','arm64','aarch64'):
        raise ValueError('fixture unavailable')
    parent = Path(tempfile.mkdtemp(prefix='rl5-fixture-comparison-', dir=scratch)).resolve()
    environment = {key:os.environ[key] for key in ('SystemRoot',) if key in os.environ}
    environment.update(PATH='', TEMP=str(parent), TMP=str(parent))
    with HeldChain(parent) as held_parent:
        results = []
        for label, executable, digest in (('current',current,current_digest),('prior',prior,prior_digest)):
            image = HeldImage(executable, digest, machine)
            try:
                root = parent / label
                created(image, root, environment)
                held_parent.verify()
                with HeldChain(root) as held_root:
                    result = snapshot(root)
                    held_root.verify()
                image.verify()
                held_parent.verify()
                results.append(result)
            finally:
                image.close()
        if not equal(*results): raise ValueError('fixture comparison unavailable')
        held_parent.verify()
    return {'schema':'service-lasso.reader-fixture-comparison.v1','qualified':False,
            'sourceBinding':'unverified','outcome':'matched',
            'fixture':'retained','readerInspection':False}
