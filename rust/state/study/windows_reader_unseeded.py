"""Generated two-root unseeded observation; no source provenance is asserted."""
from contextlib import ExitStack
import os
from pathlib import Path
import platform
import tempfile
from prior_reader import READERS
import windows_reader_phase_policy as policy
from windows_reader_phase_run import inspect

SCHEMA='service-lasso.reader-unseeded.v1'
OWNER=b'state owner or write permissions are untrusted'


def classify(code,stdout,stderr):
    if type(code) is int and code==1 and stdout==b'' and stderr in (OWNER+b'\n',OWNER+b'\r\n'):
        return 'owner'
    if policy.response('ordinary',code,stdout,stderr)=='opened': return 'opened'
    raise ValueError('reader response unavailable')


def run(scratch,current,current_digest,prior,prior_digest,source,*,image_factory,chain_factory,
        snapshotter,creator,job_factory,remaining,settle):
    scratch,current,prior=Path(scratch),Path(current),Path(prior)
    if (source not in READERS or not scratch.is_absolute() or not current.is_absolute()
            or not prior.is_absolute() or not scratch.is_dir()):raise ValueError('fixture unavailable')
    machine=platform.machine().lower()
    if machine not in ('amd64','x86_64','arm64','aarch64'):raise ValueError('fixture unavailable')
    parent=Path(tempfile.mkdtemp(prefix='rl5-unseeded-',dir=scratch)).resolve()
    environment={key:os.environ[key] for key in ('SystemRoot',) if key in os.environ}
    environment.update(PATH='',TEMP=str(parent),TMP=str(parent));results=[]
    with ExitStack() as stack:
        held_parent=stack.enter_context(chain_factory(parent))
        current_image=image_factory(current,current_digest,machine);stack.callback(current_image.close)
        prior_image=image_factory(prior,prior_digest,machine);stack.callback(prior_image.close)
        for label,image in (('current-created',current_image),('prior-created',prior_image)):
            root=parent/label;creator(image,root,environment);held_parent.verify()
            with chain_factory(root) as held_root:
                held_root.verify();before=snapshotter(root);held_root.verify();prior_image.verify()
                code,stdout,stderr=inspect(prior_image,root,environment,job_factory,remaining,settle)
                observed=classify(code,stdout,stderr)
                held_root.verify();held_parent.verify();after=snapshotter(root)
                if before!=after:raise ValueError('fixture changed')
                held_root.verify();held_parent.verify();prior_image.verify();current_image.verify()
                results.append({'root':label,'response':observed,'snapshot':'matched'})
        held_parent.verify();current_image.verify();prior_image.verify()
    return {'schema':SCHEMA,'qualified':False,'sourceBinding':'unverified',
            'outcome':'observed','fixture':'retained','roots':results}
