"""Label generic comparison with assertions of an exact reviewed build workflow.

This function alone does not establish source provenance. Only the separately
reviewed workflow's exact checkout, locked fresh builds and image rechecks bind
these caller-supplied values to their sources.
"""
import json
import re
from prior_reader import READERS
from windows_reader_fixture_control import receipt

CURRENT = '422a0623f5d19770cecbb1a109f4c0eb5d287edb'
HEX = re.compile(r'^[0-9a-f]{64}$')

def attest(raw, source, current_digest, prior_digest, host):
    result = receipt(0, raw)
    if (result['outcome'] != 'matched' or source not in READERS
            or type(current_digest) is not str or not HEX.fullmatch(current_digest)
            or type(prior_digest) is not str or not HEX.fullmatch(prior_digest)
            or host not in ('win-amd64','win-arm64')):
        raise ValueError('fixture attestation unavailable')
    return {'schema':'service-lasso.reader-fixture-workflow.v1','qualified':False,
            'sourceBinding':'external-build-workflow','currentSource':CURRENT,
            'priorSource':source,'currentImageSha256':current_digest,
            'priorImageSha256':prior_digest,'host':host,'outcome':'matched',
            'fixture':'retained','readerInspection':False}
