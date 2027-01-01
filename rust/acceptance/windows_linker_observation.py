"""Closed attribution for a refused alternative linker observation."""
import json
import os
from pathlib import Path
import re

STAGES = {'member-observe', 'member-check', 'member-image', 'linker-identity', 'member-close', 'unavailable'}


def make(host, revision, run_id, attempt, result, stage):
    if (host not in {'win32-x64', 'win32-arm64'} or not re.fullmatch('[0-9a-f]{40}', revision)
            or not re.fullmatch('[1-9][0-9]*', run_id) or not re.fullmatch('[1-9][0-9]*', attempt)
            or result.get('failure') != 'observation' or stage not in STAGES
            or any(result.get(k) != v for k,v in (('host',host),('testSourceRevision',revision),('runId',run_id),('runAttempt',attempt)))):
        raise ValueError('observation attribution unavailable')
    return {'schema':'service-lasso.linker-observation.v1', 'qualified':False, 'host':host,
            'testSourceRevision':revision, 'runId':run_id, 'runAttempt':attempt,
            'profile':'lld-link', 'failure':'observation', 'stage':stage}


def write(path, row):
    expected={'schema','qualified','host','testSourceRevision','runId','runAttempt','profile','failure','stage'}
    if (type(row) is not dict or set(row)!=expected or row['schema']!='service-lasso.linker-observation.v1'
            or row['qualified'] is not False or row['profile']!='lld-link' or row['failure']!='observation'
            or make(row['host'],row['testSourceRevision'],row['runId'],row['runAttempt'],
                    {'failure':row['failure'],'host':row['host'],'testSourceRevision':row['testSourceRevision'],
                     'runId':row['runId'],'runAttempt':row['runAttempt']},row['stage']) != row):
        raise ValueError('observation attribution unavailable')
    path=Path(path)
    with path.open('x',encoding='utf-8',newline='\n') as output:
        json.dump(row,output,separators=(',',':')); output.flush(); os.fsync(output.fileno())
    if json.loads(path.read_bytes()) != row: raise ValueError('observation attribution unavailable')
