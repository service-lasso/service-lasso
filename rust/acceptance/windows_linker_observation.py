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

IMAGE_ERRORS = {'no-error','access-denied','invalid-handle','invalid-parameter','partial-copy','other','unavailable'}
IMAGE_STATES = {'live','unavailable'}


def image_category(code):
    return {0:'no-error',5:'access-denied',6:'invalid-handle',87:'invalid-parameter',299:'partial-copy'}.get(code,'other')


def make_image_detail(primary, member_state, image_error):
    if (type(primary) is not dict or primary.get('stage')!='member-image'
            or member_state not in IMAGE_STATES or image_error not in IMAGE_ERRORS):
        raise ValueError('image attribution unavailable')
    # Revalidate the entire primary closed receipt, including its identity.
    result={'failure':'observation','host':primary.get('host'),'testSourceRevision':primary.get('testSourceRevision'),
            'runId':primary.get('runId'),'runAttempt':primary.get('runAttempt')}
    if make(primary.get('host'),primary.get('testSourceRevision'),primary.get('runId'),primary.get('runAttempt'),result,'member-image') != primary:
        raise ValueError('image attribution unavailable')
    return dict(primary, schema='service-lasso.linker-image-detail.v1',memberState=member_state,imageError=image_error)


def write_image_detail(path, row):
    if type(row) is not dict or set(row)!={'schema','qualified','host','testSourceRevision','runId','runAttempt','profile','failure','stage','memberState','imageError'}:
        raise ValueError('image attribution unavailable')
    primary={key:value for key,value in row.items() if key not in ('memberState','imageError')}
    primary['schema']='service-lasso.linker-observation.v1'
    if make_image_detail(primary,row['memberState'],row['imageError']) != row:
        raise ValueError('image attribution unavailable')
    path=Path(path)
    with path.open('x',encoding='utf-8',newline='\n') as output:
        json.dump(row,output,separators=(',',':')); output.flush(); os.fsync(output.fileno())
    if json.loads(path.read_bytes()) != row: raise ValueError('image attribution unavailable')
