"""Record a fresh source-built generated fixture; unexecuted pending review."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from setup import REVISION


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--source', required=True)
    parser.add_argument('--target', choices=('linux-x64','linux-arm64'), required=True)
    parser.add_argument('--fixture', required=True)
    args = parser.parse_args()
    source, fixture = Path(args.source), Path(args.fixture)
    revision = subprocess.run(['git','-C',str(source),'rev-parse','HEAD'], check=True,
                              capture_output=True, text=True, timeout=10).stdout.strip()
    dirty = subprocess.run(['git','-C',str(source),'status','--porcelain','--untracked-files=all'],
                           check=True, capture_output=True, text=True, timeout=10).stdout
    triple = {'linux-x64':'x86_64-unknown-linux-gnu','linux-arm64':'aarch64-unknown-linux-gnu'}[args.target]
    expected = Path(os.environ['RUNNER_TEMP'])/'si10-fixture-target'/triple/'release/lasso-process-fixture'
    if revision != REVISION or dirty or fixture != expected or fixture.is_symlink() or not fixture.is_file():
        raise ValueError('source_build_unavailable')
    with fixture.open('rb') as binary:
        header = binary.read(20)
        binary.seek(0)
        digest = hashlib.file_digest(binary, 'sha256').hexdigest()
    machine = {'linux-x64':62, 'linux-arm64':183}[args.target]
    if len(header) != 20 or header[:5] != b'\x7fELF\x02' or header[5] != 1 or int.from_bytes(header[18:20], 'little') != machine:
        raise ValueError('fixture_host_mismatch')
    print(json.dumps({'source':REVISION, 'target':args.target, 'fixtureSha256':digest,
                      'build':'locked-source-release'}, sort_keys=True))


if __name__ == '__main__':
    main()
