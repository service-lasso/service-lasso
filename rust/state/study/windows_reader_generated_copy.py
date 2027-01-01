"""Copy a held generated output to a distinct strictly held native image."""
from contextlib import ExitStack
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys
import windows_reader_lld_bound as bound
from windows_reader_image_policy import MAX_IMAGE

SCHEMA = 'service-lasso.reader-generated-copy.v1'


def unavailable():
    return {'schema':SCHEMA, 'qualified':False, 'sourceBinding':'unverified',
            'outcome':'unavailable', 'processTreeExit':'unverified',
            'sourceLinks':'unavailable', 'imageSha256':None}


def copy_output(target, scratch, directories, source_factory, image_factory, writer_identity, machine):
    stack = ExitStack()
    try:
        target, scratch = Path(target), Path(scratch)
        if (not target.is_absolute() or not scratch.is_absolute() or target.parent.resolve(strict=True) != scratch.resolve(strict=True)
                or target.is_symlink() or not target.is_dir()):
            raise ValueError('generated source unavailable')
        source_path = target / 'debug' / 'state-fixture.exe'
        if source_path.is_symlink(): raise ValueError('generated source unavailable')
        source = source_factory(source_path, machine); stack.callback(source.close)
        source.verify()
        original = source._bytes(source.identity[4])
        if not 0 < len(original) <= MAX_IMAGE: raise ValueError('generated source unavailable')
        digest = hashlib.sha256(original).hexdigest()
        if digest != source.digest: raise ValueError('generated source unavailable')
        links = 'one' if source.identity[3] == 1 else 'multiple'
        root = scratch / 'rl5-state-image'
        if root.exists(): raise ValueError('generated image unavailable')
        root.mkdir(mode=0o700)
        chain = directories([str(root)]); stack.callback(chain.close); chain.verify()
        destination = root / 'state-fixture.exe'
        with destination.open('xb') as writer:
            writer.write(original); writer.flush(); os.fsync(writer.fileno())
            written = writer_identity(writer)
        chain.verify()
        held = image_factory(destination, digest, machine); stack.callback(held.close)
        if held.identity[:2] != written[:2] or held.identity[:2] == source.identity[:2]:
            raise ValueError('generated image unavailable')
        source.verify(); chain.verify(); held.verify()
        if source._bytes(source.identity[4]) != original or held._bytes(held.identity[4]) != original:
            raise ValueError('generated image unavailable')
        source.verify(); chain.verify(); held.verify()
        stack.close()
        return links, digest
    except BaseException as primary:
        try: stack.close()
        except BaseException as cleanup: raise primary from cleanup
        raise


def create(record, target, scratch, directories, source_factory, image_factory, writer_identity, machine):
    result = unavailable()
    try:
        if (not bound.valid(record) or record['outcome'] != 'built' or record['cleanup'] != 'observed'
                or record['waitResult'] != 'zero' or record['requestedLinker'] != 'held-copy'):
            raise ValueError('build unavailable')
        links,digest=copy_output(target,scratch,directories,source_factory,image_factory,writer_identity,machine)
        result.update(outcome='built',processTreeExit='verified',sourceLinks=links,imageSha256=digest)
    except BaseException: return unavailable()
    return result


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--receipt',required=True)
    parser.add_argument('--target',required=True);parser.add_argument('--scratch',required=True);args=parser.parse_args()
    result=unavailable()
    try:
        raw=Path(args.receipt).read_bytes()
        if len(raw)>4096: raise ValueError('receipt unavailable')
        from windows_reader_held_build_image import unique
        record=json.loads(raw.decode('utf-8-sig'),object_pairs_hook=unique)
        import platform, msvcrt
        from windows_reader_image import HeldImage
        from windows_reader_generated_source import GeneratedSource
        from windows_reader_msvc_held import HeldDirectories
        def writer_identity(writer):
            borrowed=HeldImage.__new__(HeldImage);borrowed.handle=msvcrt.get_osfhandle(writer.fileno())
            return borrowed._identity()
        result=create(record,args.target,args.scratch,HeldDirectories,GeneratedSource,HeldImage,writer_identity,platform.machine())
    except BaseException: pass
    print(json.dumps(result,sort_keys=True));return 0 if result['outcome']=='built' else 1

if __name__=='__main__': raise SystemExit(main())
