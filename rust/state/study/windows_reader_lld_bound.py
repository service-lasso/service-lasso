"""Generated build with held requested Rust linker, not invocation proof."""
import re
from pathlib import Path
import windows_reader_lld_copy as copy
import windows_reader_lld_observation as base

SCHEMA = 'service-lasso.reader-lld-bound.v1'
LINKER = 'CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER'


def run(helper, args, digest, cargo, bound, discover, directories, image, data, job, held, probe, writer_identity):
    stack = None
    result = unavailable()
    verified = False
    close_failed = False
    old_build = helper.build
    try:
        rust_bin = str(Path(args[3]).parent)
        stack, path, linker_digest, verify = copy.copy_linker(rust_bin, args[6], directories, image, writer_identity)
        if not re.fullmatch(r'[0-9a-f]{64}', linker_digest):
            raise ValueError('linker unavailable')
        def build(*arguments, **kwargs):
            old_env = helper.msvc_environment
            def environment():
                values = dict(old_env())
                if any(key.upper() == LINKER for key in values):
                    raise ValueError('linker unavailable')
                values[LINKER] = str(path)
                return values
            helper.msvc_environment = environment
            try:
                return old_build(*arguments, **kwargs)
            finally:
                helper.msvc_environment = old_env
        helper.build = build
        verify()
        result = base.run(helper, args, digest, cargo, bound, discover, directories, image, data, job, held, probe)
        verify()
        verified = True
    except BaseException:
        result = unavailable()
    finally:
        helper.build = old_build
        if stack is not None:
            try: stack.close()
            except BaseException: close_failed = True
    if not verified or close_failed:
        return unavailable()
    result['schema'] = SCHEMA
    result['requestedLinker'] = 'held-copy'
    result['requestedLinkerDigest'] = linker_digest
    return result


def unavailable():
    result = base.unavailable()
    result['schema'] = SCHEMA
    result['requestedLinker'] = 'unavailable'
    result['requestedLinkerDigest'] = None
    return result


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()) or value.get('schema') != SCHEMA:
        return False
    requested, digest = value['requestedLinker'], value['requestedLinkerDigest']
    original = {key: val for key, val in value.items() if key not in ('requestedLinker', 'requestedLinkerDigest')}
    original['schema'] = base.SCHEMA
    if not base.valid(original): return False
    return ((requested == 'held-copy' and type(digest) is str and re.fullmatch(r'[0-9a-f]{64}', digest) is not None)
            or (requested == 'unavailable' and digest is None and original == base.unavailable()))


def main():
    import argparse
    import json
    import subprocess
    import sys
    import windows_reader_msvc_stage as stage
    parser = argparse.ArgumentParser()
    names = ('source', 'target', 'build-dir', 'cargo', 'cargo-digest', 'cargo-home', 'scratch')
    for name in names:
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--rust-digest', required=True)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    if args.child:
        import ctypes
        import msvcrt
        import windows_reader_fixture_build_msvc as helper
        import windows_reader_msvc_bound as bound
        import windows_reader_job as job
        from windows_reader_handles import Held
        from windows_reader_image import HeldImage
        from windows_reader_msvc_discovery import discover
        from windows_reader_msvc_held import HeldDataFile, HeldDirectories, HeldNativeImage
        kernel = ctypes.WinDLL('kernel32', use_last_error=True)
        current = kernel.GetCurrentProcess
        current.argtypes = []
        current.restype = job.HANDLE
        def probe(owned):
            member = job.wintypes.BOOL()
            if not job.in_job(current(), owned.handle, ctypes.byref(member)): return None
            return bool(member.value)
        def writer_identity(writer):
            borrowed = HeldImage.__new__(HeldImage)
            borrowed.handle = msvcrt.get_osfhandle(writer.fileno())
            return borrowed._identity()
        result = run(helper, tuple(getattr(args, n.replace('-', '_')) for n in names),
                     args.rust_digest, HeldImage, bound, discover, HeldDirectories,
                     HeldNativeImage, HeldDataFile, helper.OwnedJob, Held, probe, writer_identity)
        print(json.dumps(result, sort_keys=True))
        return 0 if result['outcome'] == 'built' and result['cleanup'] == 'observed' else 1
    command = [sys.executable, '-B', str(Path(__file__).resolve()), '--child']
    for name in names:
        command.extend(['--' + name, getattr(args, name.replace('-', '_'))])
    command.extend(['--rust-digest', args.rust_digest])
    result = None
    try:
        child = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, timeout=750, check=False)
        if len(child.stdout) <= 4096:
            result = json.loads(child.stdout, object_pairs_hook=stage.control.cargo_observation.unique)
        if not valid(result) or (child.returncode == 0) != (result['outcome'] == 'built' and result['cleanup'] == 'observed'):
            result = None
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    if result is None: result = unavailable()
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' and result['cleanup'] == 'observed' else 1


if __name__ == '__main__': raise SystemExit(main())
