"""Bind an ARM-only requested Core Cargo linker to held native tool images."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import subprocess

import windows_cargo_linker_copy
import windows_linker_provenance
import windows_owned_build

TRIPLE = 'aarch64-pc-windows-msvc'
ENV_KEY = 'CARGO_TARGET_AARCH64_PC_WINDOWS_MSVC_LINKER'


def validate(row, source, core, run_id, attempt):
    keys = {'scope', 'host', 'testSourceRevision', 'coreRevision', 'runId', 'runAttempt',
            'compilerSha256', 'sourceLinkerSha256', 'copiedLinkerSha256',
            'compilerRelease', 'compilerCommit', 'linkerVersion'}
    if type(row) is not dict or set(row) != keys: raise ValueError('Core linker receipt unavailable')
    if (row['scope'] != 'arm64-requested-core-linker' or row['host'] != 'win32-arm64'
            or row['testSourceRevision'] != source or row['coreRevision'] != core
            or row['runId'] != run_id or row['runAttempt'] != attempt
            or not all(type(row[k]) is str and re.fullmatch(r'[0-9a-f]{40}', row[k])
                       for k in ('testSourceRevision', 'coreRevision', 'compilerCommit'))
            or not all(type(row[k]) is str and re.fullmatch(r'[1-9][0-9]*', row[k]) for k in ('runId', 'runAttempt'))
            or not all(type(row[k]) is str and re.fullmatch(r'[0-9a-f]{64}', row[k])
                       for k in ('compilerSha256', 'sourceLinkerSha256', 'copiedLinkerSha256'))
            or row['sourceLinkerSha256'] != row['copiedLinkerSha256']
            or not all(type(row[k]) is str and re.fullmatch(r'[A-Za-z0-9.+-]{1,64}', row[k])
                       for k in ('compilerRelease', 'linkerVersion'))):
        raise ValueError('Core linker receipt unavailable')
    return row


class Selection:
    def __init__(self, root, source_dir, env, core_revision):
        self.stack = ExitStack()
        try:
            compiler = Path(subprocess.check_output(['rustup', 'which', 'rustc'], cwd=source_dir,
                                                     env=env, text=True, timeout=20).strip())
            if not compiler.is_absolute(): raise ValueError('Core linker unavailable')
            tools, provenance = windows_linker_provenance.acquire(compiler, 'win32-arm64', source_dir, env)
            self.stack.callback(tools.close)
            self.compiler, self.compiler_bytes = compiler, provenance['compilerBytes']
            self.linked = windows_cargo_linker_copy.Copy(root, 'win32-arm64', provenance,
                                                         windows_owned_build.run, source_dir, env)
            self.stack.callback(self.linked.close)
            self.env = {key: value for key, value in env.items() if key.upper() not in {'RUSTC', ENV_KEY}}
            self.env.update(RUSTC=str(compiler), **{ENV_KEY: str(self.linked.path)})
            self.row = validate(dict(scope='arm64-requested-core-linker', host='win32-arm64',
                                     testSourceRevision=os.environ['TEST_SOURCE_SHA'], coreRevision=core_revision,
                                     runId=os.environ['GITHUB_RUN_ID'], runAttempt=os.environ['GITHUB_RUN_ATTEMPT'],
                                     compilerSha256=provenance['compilerSha'], sourceLinkerSha256=provenance['linkerSha'],
                                     copiedLinkerSha256=self.linked.sha256, compilerRelease=provenance['release'],
                                     compilerCommit=provenance['commit'], linkerVersion=provenance['linkerVersion']),
                                os.environ['TEST_SOURCE_SHA'], core_revision, os.environ['GITHUB_RUN_ID'],
                                os.environ['GITHUB_RUN_ATTEMPT'])
            self.verify()
        except BaseException as primary:
            try: self.stack.close()
            except BaseException as cleanup: raise primary from cleanup
            raise

    def verify(self):
        self.linked.verify()
        if windows_linker_provenance.file_bytes(self.compiler, 'win32-arm64') != self.compiler_bytes:
            raise ValueError('Core compiler changed')
    def close(self): self.stack.close()


def apply_existing(env, host, handles):
    """Reuse only the already-held ARM producer selection for a later build."""
    if host != 'win32-arm64': return env
    matches = [item for item in handles if isinstance(item, Selection)]
    if len(matches) != 1: raise ValueError('Core linker selection unavailable')
    selection = matches[0]; selection.verify()
    result = {key: value for key, value in env.items() if key.upper() not in {'RUSTC', ENV_KEY}}
    result.update(RUSTC=str(selection.compiler), **{ENV_KEY: str(selection.linked.path)})
    return result


def write(path, row):
    raw = json.dumps(row, sort_keys=True, separators=(',', ':')).encode()
    with Path(path).open('xb') as stream:
        stream.write(raw); stream.flush(); os.fsync(stream.fileno())
    return raw
