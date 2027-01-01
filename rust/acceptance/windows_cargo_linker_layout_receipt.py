"""Bind a closed OUT_DIR projection to the matching discovery failure."""
import json
import os

import windows_cargo_linker_artifact_diagnostic as artifact
from windows_cargo_linker_layout import CARDINALITY, LAYOUTS


def make(parent, detail, projection):
    if type(detail) is not dict or 'case' not in detail:
        raise ValueError('layout receipt unavailable')
    expected = artifact.make(parent, detail['case'], 'archive-archive-discovery', detail.get('archiveGlob', 'unavailable'))
    if detail != expected or type(projection) is not dict or set(projection) != {'check', 'build', 'sameDirectory'}:
        raise ValueError('layout receipt unavailable')
    if projection['sameDirectory'] not in {'yes', 'no', 'unavailable'}:
        raise ValueError('layout receipt unavailable')
    for phase in ('check', 'build'):
        row = projection[phase]
        metadata_counts = ('libExpected', 'libOther', 'pathExact', 'pathNormalized', 'pathOther')
        if type(row) is not dict or set(row) != {'rows', 'package', 'links', 'layout', 'lib', 'archive', 'objectO', 'objectObj', *metadata_counts}:
            raise ValueError('layout receipt unavailable')
        if (row['rows'] not in CARDINALITY or row['package'] not in {'matched', 'mismatch', 'unavailable'}
                or row['links'] not in {'matched', 'mismatch', 'unavailable'} or row['layout'] not in LAYOUTS
                or any(row[k] not in CARDINALITY for k in ('lib', 'archive', 'objectO', 'objectObj', *metadata_counts))):
            raise ValueError('layout receipt unavailable')
        counts = [row[k] for k in ('lib', 'archive', 'objectO', 'objectObj')]
        owned = row['layout'] not in {'outside-owned', 'unavailable'}
        if row['rows'] != 'one' and (row['package'] != 'unavailable' or row['links'] != 'unavailable' or row['layout'] != 'unavailable' or any(row[k] != 'unavailable' for k in metadata_counts)):
            raise ValueError('layout receipt unavailable')
        if row['package'] != 'matched' and row['layout'] != 'unavailable':
            raise ValueError('layout receipt unavailable')
        if (owned and (row['rows'] != 'one' or row['package'] != 'matched'
                       or 'unavailable' in counts)) or (not owned and any(value != 'unavailable' for value in counts)):
            raise ValueError('layout receipt unavailable')
    owned_both = all(projection[phase]['layout'] not in {'outside-owned', 'unavailable'} for phase in ('check', 'build'))
    if (projection['sameDirectory'] == 'unavailable') == owned_both:
        raise ValueError('layout receipt unavailable')
    return dict(host=parent['host'], testSourceRevision=parent['testSourceRevision'], runId=parent['runId'],
                runAttempt=parent['runAttempt'], case=detail['case'], scope='generated-out-dir-observation',
                observationTime='after-build',
                check=projection['check'], build=projection['build'], sameDirectory=projection['sameDirectory'])


def write(path, parent, detail, projection):
    row = make(parent, detail, projection)
    with path.open('x', encoding='utf-8', newline='\n') as stream:
        json.dump(row, stream, sort_keys=True, separators=(',', ':'))
        stream.flush(); os.fsync(stream.fileno())
