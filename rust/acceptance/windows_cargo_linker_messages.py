"""Project fixed Cargo host/target phase facts from bounded private JSON."""
import hashlib
import json
import tomllib

from windows_cargo_linker_fixture import LOCK

MAX = 32 * 1024 * 1024
ROOT = 'native_archive_observation'


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs): raise ValueError('cargo message unavailable')
    return result


def package_name(value):
    if type(value) is not str or '#' not in value: raise ValueError('cargo message unavailable')
    tail=value.rsplit('#',1)[-1]
    if '@' not in tail: raise ValueError('cargo message unavailable')
    name,version=tail.rsplit('@',1)
    if not name or not version: raise ValueError('cargo message unavailable')
    return name,version


def project(raw,phase):
    if type(raw) is not bytes or len(raw)>MAX or phase not in ('check','build'):
        raise ValueError('cargo message unavailable')
    locked=tomllib.loads(LOCK.decode())['package']
    versions={row['name']:row['version'] for row in locked}
    if len(versions)!=len(locked): raise ValueError('cargo message unavailable')
    scripts={};bins=[];proc_macros={};finished=[]
    for line in raw.splitlines():
        if finished: raise ValueError('cargo message unavailable')
        row=json.loads(line,object_pairs_hook=unique)
        if type(row) is not dict: raise ValueError('cargo message unavailable')
        if row.get('reason')=='build-finished':
            if row.get('success') is not True: raise ValueError('cargo message unavailable')
            finished.append(True)
        if row.get('reason')!='compiler-artifact': continue
        target=row.get('target');fresh=row.get('fresh')
        if type(target) is not dict or type(fresh) is not bool: raise ValueError('cargo message unavailable')
        kind=target.get('kind')
        if type(kind) is not list or not all(type(item) is str for item in kind): raise ValueError('cargo message unavailable')
        name,version=package_name(row.get('package_id'))
        if versions.get(name)!=version: raise ValueError('cargo message unavailable')
        if 'custom-build' in kind:
            if name in scripts: raise ValueError('cargo message unavailable')
            scripts[name]=fresh
        if 'proc-macro' in kind:
            if name in proc_macros: raise ValueError('cargo message unavailable')
            proc_macros[name]=fresh
        if 'bin' in kind:
            if name!=ROOT: raise ValueError('cargo message unavailable')
            bins.append((fresh,row.get('executable')))
    if not {'ring',ROOT} <= set(scripts) or set(proc_macros)!={'serde_derive'} or finished!=[True] or len(bins)!=1:
        raise ValueError('cargo message unavailable')
    if phase=='check':
        if any(scripts.values()) or any(proc_macros.values()) or bins[0][0] or bins[0][1] is not None:
            raise ValueError('cargo message unavailable')
    else:
        if not all(scripts.values()) or not all(proc_macros.values()) or bins[0][0] or type(bins[0][1]) is not str or not bins[0][1]:
            raise ValueError('cargo message unavailable')
    digest=hashlib.sha256('\n'.join(sorted(['script:'+x for x in scripts]+['macro:'+x for x in proc_macros])).encode('ascii')).hexdigest()
    return {'phase':phase,'hostScripts':len(scripts),'hostProcMacros':len(proc_macros),'hostScriptSetSha256':digest,
            'hostArtifactsFresh':phase=='build','targetExecutableReported':phase=='build','buildFinished':True}


def paired(check,build):
    return (check.get('phase')=='check' and build.get('phase')=='build' and
            check.get('hostScripts')==build.get('hostScripts') and
            check.get('hostProcMacros')==build.get('hostProcMacros') and
            check.get('hostScriptSetSha256')==build.get('hostScriptSetSha256'))
