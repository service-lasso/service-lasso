"""Closed lld-setting observations after the existing complete capture gate."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import windows_reader_cargo_flags as old_flags
import windows_reader_lld_flags as flags
import windows_reader_msvc_linker_compare as base
import windows_reader_msvc_stage as stage

SCHEMA = 'service-lasso.reader-lld-observation.v1'


def run(*args):
    observations = flags.unavailable()
    original = old_flags.observe
    def observe(data):
        nonlocal observations
        try:
            observations = flags.observe(data)
        except BaseException:
            observations = flags.unavailable()
        return original(data)
    old_flags.observe = observe
    try:
        result = base.run('lld-link', *args)
    finally:
        old_flags.observe = original
    if (not base.valid(result, 'lld-link') or result['waitResult'] != 'nonzero'
            or result['cleanup'] != 'observed' or result['stderrFlags'] == old_flags.unavailable()):
        observations = flags.unavailable()
    result['schema'] = SCHEMA
    result['lldText'] = observations
    return result


def unavailable():
    result = base.unavailable('lld-link')
    result['schema'] = SCHEMA
    result['lldText'] = flags.unavailable()
    return result


def valid(value):
    if type(value) is not dict or set(value) != set(unavailable()) or value.get('schema') != SCHEMA:
        return False
    detail = value['lldText']
    original = {key: val for key, val in value.items() if key != 'lldText'}
    original['schema'] = 'service-lasso.reader-msvc-linker-compare.v1'
    if not base.valid(original, 'lld-link') or not flags.valid(detail):
        return False
    return (detail == flags.unavailable() or
            (value['waitResult'] == 'nonzero' and value['cleanup'] == 'observed'
             and value['stderrFlags'] != old_flags.unavailable()))


def main():
    parser = argparse.ArgumentParser()
    names = ('source', 'target', 'build-dir', 'cargo', 'cargo-digest', 'cargo-home', 'scratch')
    for name in names:
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--rust-digest', required=True)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    if args.child:
        import ctypes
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
            if not job.in_job(current(), owned.handle, ctypes.byref(member)):
                return None
            return bool(member.value)
        result = run(helper, tuple(getattr(args, n.replace('-', '_')) for n in names),
                     args.rust_digest, HeldImage, bound, discover, HeldDirectories,
                     HeldNativeImage, HeldDataFile, helper.OwnedJob, Held, probe)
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
    if result is None:
        result = unavailable()
    print(json.dumps(result, sort_keys=True))
    return 0 if result['outcome'] == 'built' and result['cleanup'] == 'observed' else 1


if __name__ == '__main__':
    raise SystemExit(main())
