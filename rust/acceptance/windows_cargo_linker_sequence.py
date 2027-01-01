"""Sequence generated Cargo cases only after proven prior Job disposal."""

SAFE = {'verified-job-empty', 'abort-verified'}


def roots(root, name):
    from pathlib import Path
    root = Path(root)
    if not root.is_absolute() or name not in ('default', 'triple-linker'):
        raise ValueError('cargo roots unavailable')
    base = root / name
    target, build = base / 'target', base / 'build'
    if base.exists() or target == build or target in build.parents or build in target.parents:
        raise ValueError('cargo roots unavailable')
    base.mkdir(mode=0o700)
    return target, build


def run(execute):
    results = []
    for name in ('default', 'triple-linker'):
        result = execute(name)
        if (type(result) is not dict or set(result) != {'case', 'status', 'disposition'}
                or result['case'] != name or result['status'] not in {'passed', 'failed'}
                or result['disposition'] not in SAFE | {'unknown'}
                or (result['status'] == 'passed' and result['disposition'] != 'verified-job-empty')):
            raise ValueError('cargo sequence unavailable')
        results.append(result)
        if result['disposition'] not in SAFE: break
    return results
