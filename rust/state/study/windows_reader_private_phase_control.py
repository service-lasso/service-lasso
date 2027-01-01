"""Run the original phase controller with exact private generated files."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_phase_run as runner
import windows_reader_phase_control as control
import windows_reader_private_phase as private


def run(args,backend,**kwargs):
    old_seed,old_shape=runner.seed,runner.shape
    def seed(_root):pass
    def shape(root,phase):return private.create(root,phase,backend)
    runner.seed=seed;runner.shape=shape
    try:return runner.run(*args,**kwargs)
    finally:runner.seed=old_seed;runner.shape=old_shape


def main():
    parser=argparse.ArgumentParser();names=('scratch','current','current-digest','prior','prior-digest','source')
    for name in names:parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        from windows_reader_image import HeldImage
        from windows_snapshot import HeldChain,snapshot
        from windows_reader_fixture_run import created
        from windows_reader_job import OwnedJob,remaining
        from windows_reader_cleanup import settle
        from windows_reader_private_seed_native import Backend
        values=tuple(getattr(args,name.replace('-','_')) for name in names)
        result=run(values,Backend,image_factory=HeldImage,chain_factory=HeldChain,snapshotter=snapshot,creator=created,
                   job_factory=OwnedJob,remaining=remaining,settle=settle)
        print(json.dumps(result,sort_keys=True));return 0
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names:command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=750,check=False)
        result=control.receipt(child.returncode,child.stdout)
    except (OSError,subprocess.SubprocessError):result=control.unavailable()
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1

if __name__=='__main__':raise SystemExit(main())
