"""Bind closed owned-build failure attribution to a signed-test refusal."""
import json
import os
import re

import windows_owned_build
import windows_package_diagnostics
import windows_partial_progress

STAGES = {'metadata', 'fixture-build', 'test-build'}


def make(parent, owned, stage, host, source, run_id, attempt):
    if (type(parent) is not dict or not windows_partial_progress.allow_after_signed_failure(parent)
            or type(owned) is not dict or stage not in STAGES
            or host not in {'win32-x64', 'win32-arm64'}
            or type(source) is not str or not re.fullmatch(r'[0-9a-f]{40}', source)
            or any(type(value) is not str or not re.fullmatch(r'[1-9][0-9]*', value) for value in (run_id, attempt))
            or parent.get('primary') != {'stage':'build-binding', 'reason':'signed ' + stage + ' refused'}
            or parent.get('fixtureDisposition') != 'ephemeral-not-exported'):
        raise ValueError('signed build diagnostic unavailable')
    try:
        error = windows_owned_build.BuildFailure(owned['disposition'], owned['ownedStage'],
            owned['rootExitBeforeCleanup'], owned['remainingMembersBeforeCleanup'], owned['builderStageHint'],
            owned['stderrClass'], owned['membersBeforeCleanup'], owned['observedMembersAfterCleanup'])
        expected = windows_package_diagnostics.project('build-core', error)
    except (KeyError, ValueError, TypeError):
        raise ValueError('signed build diagnostic unavailable') from None
    if owned != expected or type(parent.get('cleanup')) is not list or len(parent['cleanup']) != 2 \
            or parent['cleanup'][1] != error.disposition or parent['cleanup'][0] not in {'no-prior-build-jobs','prior-build-jobs-empty'}:
        raise ValueError('signed build diagnostic unavailable')
    return dict(scope='signed-update-owned-build-failure', qualified=False, host=host,
                testSourceRevision=source, runId=run_id, runAttempt=attempt, stage=stage,
                owned={key:value for key,value in owned.items() if key != 'phase'})


def write(path, parent, owned, stage, host, source, run_id, attempt):
    value = make(parent, owned, stage, host, source, run_id, attempt)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(value, stream, sort_keys=True, separators=(',', ':'))
        stream.flush(); os.fsync(stream.fileno())
