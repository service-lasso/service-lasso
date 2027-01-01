"""Same-root unseeded/seeded generated reader observation only."""
from contextlib import ExitStack
import os
from pathlib import Path
import platform
import tempfile
from prior_reader import READERS, seed
from windows_reader_phase_run import inspect
from windows_reader_unseeded import classify
import windows_reader_seed_delta as delta

SCHEMA='service-lasso.reader-seed-ab.v1'


def run(scratch,current,current_digest,prior,prior_digest,source,*,image_factory,chain_factory,
        snapshotter,creator,job_factory,remaining,settle):
    scratch,current,prior=Path(scratch),Path(current),Path(prior)
    if (source not in READERS or not scratch.is_absolute() or not current.is_absolute()
            or not prior.is_absolute() or not scratch.is_dir()):raise ValueError('fixture unavailable')
    machine=platform.machine().lower()
    if machine not in ('amd64','x86_64','arm64','aarch64'):raise ValueError('fixture unavailable')
    parent=Path(tempfile.mkdtemp(prefix='rl5-seed-ab-',dir=scratch)).resolve()
    environment={key:os.environ[key] for key in ('SystemRoot',) if key in os.environ}
    environment.update(PATH='',TEMP=str(parent),TMP=str(parent))
    with ExitStack() as stack:
        held_parent=stack.enter_context(chain_factory(parent))
        current_image=image_factory(current,current_digest,machine);stack.callback(current_image.close)
        prior_image=image_factory(prior,prior_digest,machine);stack.callback(prior_image.close)
        root=parent/'current-created';creator(current_image,root,environment);held_parent.verify()
        with chain_factory(root) as held_root:
            held_root.verify();before=snapshotter(root);held_root.verify();prior_image.verify()
            initial=classify(*inspect(prior_image,root,environment,job_factory,remaining,settle))
            held_root.verify();held_parent.verify();after=snapshotter(root)
            if before!=after:raise ValueError('fixture changed')
            seed(root);held_root.verify();held_parent.verify();seeded=snapshotter(root)
            delta.verify(after,seeded);prior_image.verify()
            following=classify(*inspect(prior_image,root,environment,job_factory,remaining,settle))
            held_root.verify();held_parent.verify();final=snapshotter(root)
            if seeded!=final:raise ValueError('fixture changed')
            held_root.verify();held_parent.verify();prior_image.verify();current_image.verify()
    return {'schema':SCHEMA,'qualified':False,'sourceBinding':'unverified','outcome':'observed',
            'fixture':'retained','initial':initial,'seeded':following,'seedDelta':'matched','snapshots':'matched'}
