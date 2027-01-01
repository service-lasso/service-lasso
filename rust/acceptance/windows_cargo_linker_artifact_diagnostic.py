"""Bind a closed artifact substage to the matching failed comparison case."""
import json
import os

import windows_cargo_linker_artifacts as artifacts
import windows_cargo_linker_receipt as receipt

STAGES = {'archive-' + name for name in artifacts.STAGES} | {
    'executable-chain', 'executable-hold', 'executable-read', 'executable-native', 'executable-verify'}


def make(parent, case, stage, archive_glob='unavailable'):
    receipt.validate(parent)
    matches = [row for row in parent['cases'] if row['case'] == case]
    if (len(matches) != 1 or matches[0]['status'] != 'failed' or matches[0]['disposition'] != 'unknown'
            or parent['details'][case]['stage'] != 'artifacts' or stage not in STAGES
            or archive_glob not in {'zero', 'multiple', 'unavailable'}
            or (stage != 'archive-archive-discovery' and archive_glob != 'unavailable')):
        raise ValueError('artifact diagnostic unavailable')
    return dict(host=parent['host'], testSourceRevision=parent['testSourceRevision'], runId=parent['runId'],
                runAttempt=parent['runAttempt'], case=case, stage=stage, archiveGlob=archive_glob, outcome='unavailable')


def write(path, parent, case, stage, archive_glob='unavailable'):
    row = make(parent, case, stage, archive_glob)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(row, stream, sort_keys=True, separators=(',', ':'))
        stream.flush(); os.fsync(stream.fileno())
