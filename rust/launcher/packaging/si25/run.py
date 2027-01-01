"""Generated ARM64 source-build feasibility; no publication or release authority."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import resource
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import abi
import inventory

sys.path.insert(0, str(Path(__file__).resolve().parent.parent/'si10'))
import containment
import network

CORE = '226da3aee5042725c6b0a23f7a92ddd2159bf30d'
TUI = '378f5e462b4eaef8108e9d4a6fbd6e209011de70'
VERSION = '0.0.0-si20'
TARGET = 'linux-arm64'
TRIPLE = 'aarch64-unknown-linux-gnu'


def command(args, cwd, env, log, timeout=1800):
    subprocess.run([str(x) for x in args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=timeout,
                   preexec_fn=network.drop_exec_privileges)


def exact_source(source, revision):
    if source.is_symlink() or not source.is_dir(): raise ValueError('source unavailable')
    args = {'cwd': source, 'text': True, 'stderr': subprocess.DEVNULL, 'timeout': 15,
            'preexec_fn': network.drop_exec_privileges}
    if subprocess.check_output(['git', 'rev-parse', 'HEAD'], **args).strip() != revision:
        raise ValueError('source unavailable')
    if subprocess.check_output(['git', 'status', '--porcelain', '--untracked-files=all'], **args):
        raise ValueError('source unavailable')


def image_abi(members, directory, env, log):
    results = {}
    for name, data in members.items():
        if name.endswith('.json'): continue
        path = directory / name
        with path.open('xb') as output: output.write(data)
        # Both exit status and output are required; no readelf output leaves this job.
        def limit_output():
            network.drop_exec_privileges()
            resource.setrlimit(resource.RLIMIT_FSIZE, (1024 * 1024, 1024 * 1024))
        output_path = directory / (name + '.readelf')
        with output_path.open('xb') as output:
            subprocess.run(['readelf', '-W', '-V', '-l', '-d', str(path)], env=env,
                           stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.DEVNULL,
                           preexec_fn=limit_output, timeout=30, check=True)
        if output_path.stat().st_size >= 1024 * 1024:
            raise ValueError('ABI observation unavailable')
        results[name] = abi.parse(output_path.read_bytes().decode('ascii'))
    return results


@contextmanager
def phase(emit, name):
    try:
        yield
    except BaseException:
        emit(name, 'failed')
        raise
    else:
        emit(name, 'passed')


def execute(core, tui, temp, gate, emit):
    with phase(emit, 'host-source'):
        if (platform.system() != 'Linux' or platform.machine().lower() not in ('aarch64','arm64')
                or os.confstr('CS_GNU_LIBC_VERSION') != 'glibc 2.35'):
            raise ValueError('host unavailable')
        exact_source(core, CORE)
        exact_source(tui, TUI)
        if sys.version_info[:3] != (3,13,18): raise ValueError('python unavailable')
        if temp.is_symlink() or not temp.is_absolute() or not temp.is_dir():
            raise ValueError('temporary root unavailable')
    with phase(emit, 'workspace'):
        root = Path(tempfile.mkdtemp(prefix='si20-generated-', dir=temp))
        for name in ('home', 'tmp', 'gocache', 'gomodcache', 'gopath', 'core-images', 'tui-images'):
            (root / name).mkdir(mode=0o700)
        env = {key: os.environ[key] for key in ('PATH','RUSTUP_HOME','CARGO_HOME') if key in os.environ}
        env.update({'HOME':str(root/'home'), 'TMPDIR':str(root/'tmp'),
                    'GOCACHE':str(root/'gocache'), 'GOMODCACHE':str(root/'gomodcache'),
                    'GOPATH':str(root/'gopath'), 'GOWORK':'off', 'GOTOOLCHAIN':'local',
                    'RUSTUP_TOOLCHAIN':'1.99.0', 'CARGO_INCREMENTAL':'0'})
    with phase(emit, 'toolchain'):
        rust = subprocess.check_output(['rustc','--version'], env=env, text=True, timeout=15,
                                       preexec_fn=network.drop_exec_privileges).strip()
        go = subprocess.check_output(['go','version'], env=env, text=True, timeout=15,
                                       preexec_fn=network.drop_exec_privileges).strip()
        if not rust.startswith('rustc 1.99.0 ') or go != 'go version go1.26.11 linux/arm64':
            raise ValueError('toolchain unavailable')
    log = root / 'private.log'
    fixture_target = root / 'fixture-target'
    with phase(emit, 'fixture-build'):
        command(['cargo','build','--locked','--release','--manifest-path',
                 core/'rust/process/Cargo.toml','--target',TRIPLE,'--target-dir',fixture_target,
                 '--bin','lasso-process-fixture'], core, dict(env,CARGO_BUILD_BUILD_DIR=str(root/'fixture-build')), log)
    fixture = fixture_target/TRIPLE/'release/lasso-process-fixture'
    core_output = root/'core-package'
    with phase(emit, 'core-build'):
        command([sys.executable, core/'rust/launcher/packaging/build.py', '--output',core_output,
                 '--target-dir',root/'core-target','--expected-target',TARGET,
                 '--source-revision',CORE,'--version',VERSION], core, dict(env,CARGO_BUILD_BUILD_DIR=str(root/'core-build')), log)
    with phase(emit, 'core-inventory'):
        core_archive = core_output/f'service-lasso-{VERSION}-{TARGET}.tar.gz'
        if core_archive.stat().st_size > inventory.MAX_ARCHIVE: raise ValueError('archive unavailable')
        raw = core_archive.read_bytes()
        core_members = inventory.inspect(raw,inventory.CORE)
        core_hash = inventory.hashes(raw,core_members)
    with phase(emit, 'core-abi'):
        core_abi = image_abi(core_members,root/'core-images',env,log)
    for script in ('qualify.py','lifecycle.py'):
        with phase(emit, 'core-'+script.removesuffix('.py')):
            command([sys.executable, core/'rust/launcher/packaging'/script,
                     '--directory',core_output,'--version',VERSION,'--source-revision',CORE,
                     '--target',TARGET,'--archive-sha256',core_hash['archive'],
                     '--fixture',fixture], core, env, log)
    with phase(emit, 'first-reap'):
        gate('first')
    with phase(emit, 'tui-build'):
        tui_output=root/'tui-package'
        tui_env=dict(env,RELEASE_VERSION=VERSION,RELEASE_SHA=TUI,
                     CARGO_BUILD_BUILD_DIR=str(root/'tui-build'))
        command([sys.executable,tui/'scripts/build-native-archive.py',tui_output,'linux-arm64'],
                tui,tui_env,log)
    with phase(emit, 'tui-inventory'):
        tui_archive=tui_output/f'service-lasso-tui-{VERSION}-linux-arm64.tar.gz'
        if tui_archive.stat().st_size > inventory.MAX_ARCHIVE: raise ValueError('archive unavailable')
        raw=tui_archive.read_bytes()
        tui_members=inventory.inspect(raw,inventory.TUI)
        tui_hash=inventory.hashes(raw,tui_members)
    with phase(emit, 'tui-abi'):
        tui_abi=image_abi(tui_members,root/'tui-images',env,log)
    with phase(emit, 'final-source'):
        exact_source(core, CORE)
        exact_source(tui, TUI)
    with phase(emit, 'second-reap'):
        gate('second')
    result={'schema':'service-lasso.si20.v1','qualified':False,'published':False,
            'outcome':'observed','target':TARGET,'controllerLibc':'2.35',
            'sources':{'core':CORE,'tui':TUI},'toolchains':{'python':'3.13.18','rust':'1.99.0','go':'1.26.11'},
            'core':core_hash,'tui':tui_hash,
            'abi':{'core':core_abi,'tui':tui_abi},
            'checks':['core-build','core-qualify','core-lifecycle','tui-canonical']}
    return result


PHASES=('host-source','workspace','toolchain','fixture-build','core-build',
        'core-inventory','core-abi','core-qualify','core-lifecycle','first-reap',
        'tui-build','tui-inventory','tui-abi','final-source','second-reap')


def candidate_valid(candidate):
    keys={'schema','qualified','published','outcome','target','controllerLibc',
          'sources','toolchains','core','tui','abi','checks'}
    if (not isinstance(candidate,dict) or set(candidate)!=keys or
            candidate['schema']!='service-lasso.si20.v1' or candidate['qualified'] is not False or
            candidate['published'] is not False or candidate['outcome']!='observed' or
            candidate['target']!=TARGET or candidate['controllerLibc']!='2.35' or
            candidate['sources']!={'core':CORE,'tui':TUI} or
            candidate['toolchains']!={'python':'3.13.18','rust':'1.99.0','go':'1.26.11'} or
            candidate['checks']!=['core-build','core-qualify','core-lifecycle','tui-canonical'] or
            not isinstance(candidate['abi'],dict) or set(candidate['abi'])!={'core','tui'}):
        return False
    for role,expected in (('core',inventory.CORE),('tui',inventory.TUI)):
        entry=candidate[role]
        if (not isinstance(entry,dict) or set(entry)!={'archive','members'} or
                not isinstance(entry['members'],dict) or set(entry['members'])!=expected): return False
        if any(not isinstance(value,str) or not re.fullmatch(r'[0-9a-f]{64}',value)
               for value in [entry['archive'],*entry['members'].values()]): return False
        images=expected-{'core-components.json','core-provenance.json'}
        records=candidate['abi'][role]
        if not isinstance(records,dict) or set(records)!=images: return False
        for record in records.values():
            if not isinstance(record,dict) or set(record)!={'strongMax','weak'}: return False
            strong=record['strongMax']; weak=record['weak']
            if strong is not None and (not isinstance(strong,str) or not re.fullmatch(r'[0-9]+(?:\.[0-9]+)+',strong)
                                       or tuple(map(int,strong.split('.')))>(2,35)): return False
            if not isinstance(weak,list) or any(not isinstance(v,str) or not re.fullmatch(r'[0-9]+(?:\.[0-9]+)+',v) for v in weak): return False
    return True


def summarize(raw, containment_status, result):
    if len(raw)>8192 or containment_status not in ('completed','timeout','failed','invalid'):
        raise ValueError('observation unavailable')
    events=[]
    for line in raw.splitlines():
        row=json.loads(line)
        if (not isinstance(row,dict) or set(row)!={'phase','status'} or
                row['status'] not in ('passed','failed') or len(events)>=len(PHASES) or
                row['phase']!=PHASES[len(events)] or any(x['status']=='failed' for x in events)):
            raise ValueError('observation unavailable')
        events.append(row)
    complete=(containment_status=='completed' and len(events)==len(PHASES) and
              all(row['status']=='passed' for row in events) and candidate_valid(result))
    response={'schema':'service-lasso.si25.v1','qualified':False,'published':False,
              'outcome':'observed' if complete else 'partial' if events else 'unavailable',
              'containment':containment_status,'events':events}
    if complete: response['candidate']=result
    return response


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--core',type=Path,required=True)
    parser.add_argument('--tui',type=Path,required=True)
    parser.add_argument('--temp',type=Path,required=True)
    args=parser.parse_args()
    read_fd,write_fd=os.pipe2(os.O_CLOEXEC|os.O_NONBLOCK)
    def emit(name,status):
        if name not in PHASES or status not in ('passed','failed'): return
        try: os.write(write_fd,json.dumps({'phase':name,'status':status},separators=(',',':')).encode()+b'\n')
        except OSError: pass
    result=None
    try:
        result=containment.run_init(lambda gate: execute(args.core,args.tui,args.temp,gate,emit),timeout=7200)
        status='completed' if isinstance(result,dict) else 'invalid'
    except TimeoutError:
        status='timeout'
    except BaseException:
        status='failed'
    finally:
        os.close(write_fd)
    raw=bytearray()
    try:
        while True:
            try: chunk=os.read(read_fd,8193-len(raw))
            except BlockingIOError: break
            if not chunk: break
            raw.extend(chunk)
            if len(raw)>8192: raise ValueError('observation unavailable')
    finally:
        os.close(read_fd)
    try:
        receipt=summarize(bytes(raw),status,result)
    except Exception:
        receipt={'schema':'service-lasso.si25.v1','qualified':False,'published':False,
                 'outcome':'unavailable','containment':'invalid','events':[]}
    print(json.dumps(receipt,sort_keys=True))
    return 0 if receipt['outcome']=='observed' else 1


if __name__ == '__main__': raise SystemExit(main())
