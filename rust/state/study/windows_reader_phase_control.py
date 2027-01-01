"""Closed generated prior-reader phase result; source provenance is external."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
from prior_reader import PHASES
from windows_reader_phase_policy import OPEN

SCHEMA = 'service-lasso.reader-windows-phases.v1'


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result: raise ValueError('duplicate')
        result[key] = value
    return result


def unavailable():
    return {'schema':SCHEMA, 'qualified':False, 'sourceBinding':'unverified',
            'outcome':'unavailable', 'fixture':'runner-teardown', 'cleanup':'unverified'}


def receipt(code, raw):
    try: value = json.loads(raw, object_pairs_hook=unique) if isinstance(raw, bytes) and len(raw) <= 4096 else None
    except (ValueError, UnicodeError, TypeError): value = None
    if (type(code) is not int or code != 0 or type(value) is not dict
            or set(value) != {'schema','qualified','sourceBinding','outcome','fixture','phases'}
            or value['schema'] != SCHEMA or value['qualified'] is not False
            or value['sourceBinding'] != 'unverified' or value['outcome'] != 'matched'
            or value['fixture'] != 'retained' or type(value['phases']) is not list
            or len(value['phases']) != len(PHASES)):
        return unavailable()
    for phase, row in zip(PHASES, value['phases']):
        if (type(row) is not dict or set(row) != {'phase','outcome','snapshot'} or row['phase'] != phase
                or row['outcome'] != ('opened' if phase in OPEN else 'refused') or row['snapshot'] != 'matched'):
            return unavailable()
    return value


def main():
    parser=argparse.ArgumentParser();names=('scratch','current','current-digest','prior','prior-digest','source')
    for name in names: parser.add_argument('--'+name,required=True)
    parser.add_argument('--child',action='store_true');args=parser.parse_args()
    if args.child:
        from windows_reader_phase_run import run
        from windows_reader_image import HeldImage
        from windows_snapshot import HeldChain, snapshot
        from windows_reader_fixture_run import created
        from windows_reader_job import OwnedJob, remaining
        from windows_reader_cleanup import settle
        value=run(args.scratch,args.current,args.current_digest,args.prior,args.prior_digest,args.source,
                  image_factory=HeldImage,chain_factory=HeldChain,snapshotter=snapshot,creator=created,
                  job_factory=OwnedJob,remaining=remaining,settle=settle)
        print(json.dumps(value,sort_keys=True)); return 0
    command=[sys.executable,'-B',str(Path(__file__).resolve()),'--child']
    for name in names: command.extend(['--'+name,getattr(args,name.replace('-','_'))])
    try:
        child=subprocess.run(command,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL,timeout=750,check=False)
        result=receipt(child.returncode,child.stdout)
    except (OSError,subprocess.SubprocessError): result=unavailable()
    print(json.dumps(result,sort_keys=True)); return 0 if result['outcome']=='matched' else 1

if __name__=='__main__': raise SystemExit(main())
