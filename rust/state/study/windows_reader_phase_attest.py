"""Attach exact reviewed external workflow assertions to a generic phase result."""
import argparse
import json
import re
from prior_reader import READERS
from windows_reader_phase_control import receipt

CURRENT='422a0623f5d19770cecbb1a109f4c0eb5d287edb'
HEX=re.compile(r'[0-9a-f]{64}')


def attest(raw, source, current_digest, prior_digest, host):
    result=receipt(0,raw)
    if (result['outcome']!='matched' or source not in READERS or host!='win-arm64'
            or type(current_digest) is not str or not HEX.fullmatch(current_digest)
            or type(prior_digest) is not str or not HEX.fullmatch(prior_digest)):
        raise ValueError('phase attestation unavailable')
    return {'schema':'service-lasso.reader-windows-phase-workflow.v1','qualified':False,
            'sourceBinding':'external-build-workflow','currentSource':CURRENT,'priorSource':source,
            'currentImageSha256':current_digest,'priorImageSha256':prior_digest,'host':host,
            'outcome':'matched','fixture':'retained','readerInspection':True,'phases':result['phases']}


def main():
    parser=argparse.ArgumentParser()
    for name in ('receipt','source','current-digest','prior-digest','host'): parser.add_argument('--'+name,required=True)
    args=parser.parse_args()
    try:
        with open(args.receipt,'rb') as stream: raw=stream.read(4097)
        result=attest(raw,args.source,args.current_digest,args.prior_digest,args.host)
    except (OSError,ValueError):
        result={'schema':'service-lasso.reader-windows-phase-workflow.v1','qualified':False,
                'sourceBinding':'unavailable','outcome':'unavailable'}
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='matched' else 1

if __name__=='__main__': raise SystemExit(main())
