"""Closed generated Cargo-comparison receipt; never retain tool output or paths."""
import json
import os
import re

HEX40 = re.compile(r'^[0-9a-f]{40}$')
HEX64 = re.compile(r'^[0-9a-f]{64}$')
NUM = re.compile(r'^[1-9][0-9]*$')
STAGES = {'setup', 'verify-check', 'check', 'check-projection', 'verify-build', 'build',
          'build-projection', 'artifacts', 'run', 'run-projection', 'verify-final', 'complete'}
PHASE_STAGES = {'not-attempted', 'unavailable', 'spawn', 'capture-start', 'root-wait', 'observer-settle',
                'job-empty', 'job-close', 'exit-status', 'output', 'handle-close'}


def validate(row):
    keys = {'qualified', 'host', 'testSourceRevision', 'runId', 'runAttempt', 'compilerSha256',
            'cargoSha256', 'sourceLinkerSha256', 'copiedLinkerSha256', 'coreLockSha256', 'fixtureSha256', 'coreLockSourceRevision', 'coreLockBlob',
            'distinctLinkerIdentity', 'cases', 'details', 'witnessScope', 'abiQualified', 'installedQualified'}
    if type(row) is not dict or set(row) != keys: raise ValueError('cargo receipt unavailable')
    if (row['host'] not in {'win32-x64', 'win32-arm64'} or row['qualified'] is not False
            or row['abiQualified'] is not False or row['installedQualified'] is not False
            or row['distinctLinkerIdentity'] is not True or row['witnessScope'] != 'phase-only'
            or row['coreLockSourceRevision'] != '0dc12d258cce7fe02c514d4ec40ecda36c07176c'
            or row['coreLockBlob'] != '69dcee253caa45b68343aa882d8a6add03bc5e92'
            or type(row['testSourceRevision']) is not str or not HEX40.fullmatch(row['testSourceRevision'])
            or any(type(row[k]) is not str or not NUM.fullmatch(row[k]) for k in ('runId', 'runAttempt'))):
        raise ValueError('cargo receipt unavailable')
    for key in ('compilerSha256', 'cargoSha256', 'sourceLinkerSha256', 'copiedLinkerSha256', 'coreLockSha256', 'fixtureSha256'):
        if type(row[key]) is not str or not HEX64.fullmatch(row[key]): raise ValueError('cargo receipt unavailable')
    if row['sourceLinkerSha256'] != row['copiedLinkerSha256']: raise ValueError('cargo receipt unavailable')
    cases, details = row['cases'], row['details']
    if type(cases) is not list or len(cases) not in (1, 2) or type(details) is not dict:
        raise ValueError('cargo receipt unavailable')
    names = ['default', 'triple-linker'][:len(cases)]
    if set(details) != set(names): raise ValueError('cargo receipt unavailable')
    for item, name in zip(cases, names):
        if (type(item) is not dict or set(item) != {'case', 'status', 'disposition'} or item['case'] != name
                or item['status'] not in {'passed', 'failed'}
                or item['disposition'] not in {'verified-job-empty', 'abort-verified', 'unknown'}
                or (item['status'] == 'passed' and item['disposition'] != 'verified-job-empty')):
            raise ValueError('cargo receipt unavailable')
        detail = details[name]
        required = {'stage', 'phaseStage', 'checkWitness', 'buildWitness'}
        complete = {'objectSha256', 'archiveSha256', 'executableSha256', 'hostScripts', 'hostProcMacros'}
        if type(detail) is not dict or set(detail) not in (required, required | complete) or detail['stage'] not in STAGES:
            raise ValueError('cargo receipt unavailable')
        if detail['phaseStage'] not in PHASE_STAGES: raise ValueError('cargo receipt unavailable')
        for key in ('checkWitness', 'buildWitness'):
            if detail[key] not in {'not-applicable', 'observed', 'unavailable'}: raise ValueError('cargo receipt unavailable')
            if name == 'default' and detail[key] == 'observed': raise ValueError('cargo receipt unavailable')
            if name == 'triple-linker' and detail[key] == 'not-applicable': raise ValueError('cargo receipt unavailable')
        if item['status'] == 'failed' and detail['stage'] == 'complete': raise ValueError('cargo receipt unavailable')
        if item['status'] == 'passed':
            if detail['stage'] != 'complete' or set(detail) != required | complete: raise ValueError('cargo receipt unavailable')
            if name == 'triple-linker' and any(detail[k] != 'observed' for k in ('checkWitness', 'buildWitness')):
                raise ValueError('cargo receipt unavailable')
        if set(detail) == required | complete:
            if any(type(detail[k]) is not str or not HEX64.fullmatch(detail[k]) for k in ('objectSha256', 'archiveSha256', 'executableSha256')):
                raise ValueError('cargo receipt unavailable')
            if (type(detail['hostScripts']) is not int or not 1 <= detail['hostScripts'] <= 128
                    or type(detail['hostProcMacros']) is not int or detail['hostProcMacros'] != 1):
                raise ValueError('cargo receipt unavailable')
    if len(cases) == 2 and cases[0]['disposition'] == 'unknown': raise ValueError('cargo receipt unavailable')


def write(path, row):
    validate(row)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(row, stream, separators=(',', ':'), sort_keys=True)
        stream.flush(); os.fsync(stream.fileno())
