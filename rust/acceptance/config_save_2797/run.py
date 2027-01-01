"""Run an exact pinned source overlay in a fresh generated root; emit a closed receipt."""
import json, os, re, shutil, subprocess, sys, tempfile
from pathlib import Path
from instrument import instrument

PIN = '5fae004d61127b7d7f369d9d27627dcb163950b5'
STAGES = ('request-entry','backup-directory','backup-content','backup-metadata','temporary-content','rename','audit-success','audit-failure','response')
CATEGORIES = ('none','EACCES','EPERM','ENOENT','EEXIST','EBUSY','EINVAL','ENOSPC','other')
MARKER = re.compile(r'^DIAG2797:([a-z-]+):(passed|failed):([A-Z]+|none|other)$')


def unique(pairs):
    value = {}
    for key, item in pairs:
        if key in value: raise ValueError("duplicate key")
        value[key] = item
    return value


def closed(stdout, stderr):
    if len(stdout) > 262144 or len(stderr) > 262144:
        raise ValueError('output limit')
    rows = {}
    order = []
    for line in stderr.decode('utf8', 'strict').splitlines():
        if not line.startswith('DIAG2797:'):
            continue
        match = MARKER.fullmatch(line)
        if not match:
            raise ValueError('invalid stage')
        stage, outcome, category = match.groups()
        if stage not in STAGES or stage in rows or category not in CATEGORIES:
            raise ValueError('invalid stage')
        if (outcome == 'passed') != (category == 'none'):
            raise ValueError('invalid category')
        rows[stage] = {'outcome': outcome, 'category': category}
        order.append(stage)
    matches = [line for line in stdout.decode('utf8', 'strict').splitlines() if line.startswith('{"schema":"service-lasso.config-save-2797.v1"')]
    if len(matches) != 1:
        raise ValueError('missing result')
    result = json.loads(matches[0], object_pairs_hook=unique)
    if (set(result) != {'schema','get','putCount','status','final','backup'} or result['get'] != 'passed'
        or type(result['putCount']) is not int or result['putCount'] != 1 or type(result['status']) is not int or not 100 <= result['status'] <= 599
        or result['final'] not in ('original','updated','other','unavailable')
        or result['backup'] not in ('original','updated','other','absent','ambiguous','unavailable')):
        raise ValueError('invalid result')
    if not order or order[0] != 'request-entry' or rows['request-entry']['outcome'] != 'passed':
        raise ValueError('missing entry')
    operations = STAGES[1:6]
    prefix = [stage for stage in order if stage in operations]
    if prefix != list(operations[:len(prefix)]) or order != ['request-entry'] + prefix + [stage for stage in order if stage in STAGES[6:]]:
        raise ValueError('invalid sequence')
    failed = [i for i, stage in enumerate(prefix) if rows[stage]['outcome'] == 'failed']
    if len(failed) > 1 or (failed and failed[0] != len(prefix)-1):
        raise ValueError('invalid failure sequence')
    tail = order[1+len(prefix):]
    if tail not in ([], ['audit-failure'], ['audit-success'], ['audit-success','audit-failure'], ['audit-success','response']):
        raise ValueError('invalid audit sequence')
    if 'audit-success' in tail and (len(prefix) != len(operations) or failed):
        raise ValueError('premature audit')
    if 'audit-failure' in tail and 'audit-success' in tail and rows['audit-success']['outcome'] != 'failed':
        raise ValueError('invalid audit failure')
    if 'response' in tail and (rows['audit-success']['outcome'] != 'passed' or rows['response']['outcome'] != 'passed'):
        raise ValueError('invalid response')
    if result['status'] != 200 and 'response' in tail:
        raise ValueError('inconsistent response')
    if result['status'] == 200 and (any(rows.get(stage, {}).get('outcome') != 'passed' for stage in STAGES if stage != 'audit-failure') or 'audit-failure' in rows or result['final'] != 'updated' or result['backup'] != 'original'):
        raise ValueError('inconsistent success')
    result['stages'] = {stage: rows.get(stage, {'outcome':'not-reached','category':'none'}) for stage in STAGES}
    result['attribution'] = 'completed' if result['status'] == 200 else ('stage-failed' if any(row['outcome'] == 'failed' for row in rows.values()) else 'pre-hook-or-unavailable')
    result['qualified'] = False
    return result


def run(source):
    source = source.resolve(strict=True)
    head = subprocess.check_output(['git','-C',str(source),'rev-parse','HEAD'], text=True).strip()
    clean = subprocess.check_output(['git','-C',str(source),'status','--porcelain'], text=True)
    if head != PIN or clean:
        raise ValueError('pinned source required')
    root = Path(tempfile.mkdtemp(prefix='config-save-2797-'))
    overlay = root / 'source'
    shutil.copytree(source, overlay, ignore=shutil.ignore_patterns('.git','node_modules','dist','target'))
    instrument(overlay)
    npm = 'npm.cmd' if os.name == 'nt' else 'npm'
    for cmd in ([npm,'ci','--ignore-scripts','--no-audit','--no-fund'], [npm,'run','build']):
        subprocess.run(cmd, cwd=overlay, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=600)
    trial = Path(__file__).with_name('trial.mjs').resolve()
    env = dict(os.environ)
    for name in tuple(env):
        if name.startswith(('SERVICE_LASSO_', 'LASSO_')):
            del env[name]
    env['HOME'] = str(root); env['USERPROFILE'] = str(root)
    proc = subprocess.run(['node',str(trial),str(overlay),str(root/'fixture')], cwd=overlay, env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    result = closed(proc.stdout, proc.stderr)
    result['source'] = PIN
    result['trialExit'] = proc.returncode
    result['outcome'] = 'passed' if proc.returncode == 0 and result['status'] == 200 else 'observed-failure'
    if proc.returncode == 0 and result['status'] == 200:
        shutil.rmtree(root)
    return result


if __name__ == '__main__':
    try:
        if len(sys.argv) != 2: raise ValueError('source required')
        result = run(Path(sys.argv[1]))
        print(json.dumps(result, sort_keys=True))
        if result['outcome'] != 'passed': sys.exit(1)
    except Exception:
        print(json.dumps({'schema':'service-lasso.config-save-2797.v1','outcome':'unavailable','qualified':False},sort_keys=True))
        sys.exit(1)
