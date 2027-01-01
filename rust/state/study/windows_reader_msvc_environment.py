"""Parse a private generated initializer transcript; never print its values."""
import ntpath
import re

LIMIT = 262144
REQUIRED = frozenset({'PATH', 'INCLUDE', 'LIB', 'LIBPATH', 'VCTOOLSINSTALLDIR',
                      'WINDOWSSDKDIR', 'WINDOWSSDKVERSION', 'VSCMD_ARG_HOST_ARCH',
                      'VSCMD_ARG_TGT_ARCH'})
FORBIDDEN = frozenset({'CL', '_CL_', 'LINK', '_LINK_'})


def parse(raw):
    if not isinstance(raw, bytes) or len(raw) > LIMIT or len(raw) % 2:
        raise ValueError('environment unavailable')
    try: text = raw.decode('utf-16-le', errors='strict')
    except UnicodeDecodeError: raise ValueError('environment unavailable') from None
    if '\x00' in text or not text.endswith('\r\n'):
        raise ValueError('environment unavailable')
    result = {}; seen = set()
    for line in text.split('\r\n')[:-1]:
        if not line or '=' not in line: raise ValueError('environment unavailable')
        key, value = line.split('=', 1)
        normalized = key.upper()
        if not key or normalized in seen or normalized in FORBIDDEN:
            raise ValueError('environment unavailable')
        seen.add(normalized)
        if normalized in REQUIRED:
            if not value or len(value) > 32767: raise ValueError('environment unavailable')
            result[normalized] = value
    if set(result) != REQUIRED or result['VSCMD_ARG_HOST_ARCH'].lower() != 'arm64' or result['VSCMD_ARG_TGT_ARCH'].lower() != 'arm64':
        raise ValueError('environment unavailable')
    return result


def paths(value):
    if not isinstance(value, str) or not value: raise ValueError('environment unavailable')
    result=[]
    for item in value.split(';'):
        if (not item or any(ord(char) < 32 or char in '"%<>|&^!' for char in item) or not ntpath.isabs(item)
                or item.startswith(('\\\\', '//')) or any(part in ('.', '..') for part in item.replace('/', '\\').split('\\'))):
            raise ValueError('environment unavailable')
        drive, tail = ntpath.splitdrive(item)
        if not re.fullmatch(r'[A-Za-z]:', drive) or ':' in tail:
            raise ValueError('environment unavailable')
        for part in tail.replace('/', '\\').split('\\'):
            if not part: continue
            stem = part.split('.', 1)[0].upper()
            if (part.endswith(('.', ' ')) or stem in {'CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$'}
                    or re.fullmatch(r'(?:COM|LPT)[1-9¹²³]', stem)):
                raise ValueError('environment unavailable')
        normalized=ntpath.normcase(ntpath.normpath(item))
        if normalized in result: raise ValueError('environment unavailable')
        result.append(normalized)
    return result


def select(projected, approved_roots):
    """Lexically constrain private values; callers must also hold every path."""
    if (type(projected) is not dict or set(projected) != REQUIRED
            or any(type(value) is not str for value in projected.values())
            or projected['VSCMD_ARG_HOST_ARCH'].lower() != 'arm64'
            or projected['VSCMD_ARG_TGT_ARCH'].lower() != 'arm64'):
        raise ValueError('environment unavailable')
    roots = []
    for value in approved_roots:
        one = paths(value)
        if len(one) != 1 or one[0] in roots: raise ValueError('environment unavailable')
        roots.extend(one)
    if not roots: raise ValueError('environment unavailable')
    selected = {}
    for name in ('PATH', 'INCLUDE', 'LIB', 'LIBPATH'):
        entries = paths(projected[name])
        for entry in entries:
            try: matched = any(ntpath.commonpath((root, entry)) == root for root in roots)
            except ValueError: matched = False
            if not matched: raise ValueError('environment unavailable')
        selected[name] = entries
    vc = paths(projected['VCTOOLSINSTALLDIR'])
    sdk = paths(projected['WINDOWSSDKDIR'])
    if len(vc) != 1 or len(sdk) != 1: raise ValueError('environment unavailable')
    for directory in (vc[0], sdk[0]):
        try: matched = any(ntpath.commonpath((root, directory)) == root for root in roots)
        except ValueError: matched = False
        if not matched: raise ValueError('environment unavailable')
    version = projected['WINDOWSSDKVERSION'].rstrip('\\/')
    if not re.fullmatch(r'[0-9]+(?:\.[0-9]+){3}', version):
        raise ValueError('environment unavailable')
    required_libraries = [ntpath.join(vc[0], 'lib', 'arm64'),
                          ntpath.join(sdk[0], 'lib', version, 'um', 'arm64'),
                          ntpath.join(sdk[0], 'lib', version, 'ucrt', 'arm64')]
    if not all(item in selected['LIB'] for item in required_libraries):
        raise ValueError('environment unavailable')
    return selected, required_libraries


def initializer_arguments(batch, approved_vs_root):
    """Build a fixed cmd.exe command only after strict local path admission."""
    target = paths(batch)
    roots = paths(approved_vs_root)
    if len(target) != 1 or len(roots) != 1:
        raise ValueError('environment unavailable')
    try: inside = ntpath.commonpath((roots[0], target[0])) == roots[0]
    except ValueError: inside = False
    if (not inside or ntpath.basename(target[0]) != 'vsdevcmd.bat'
            or not re.fullmatch(r'[a-z0-9_ .()\\:-]+', target[0])):
        raise ValueError('environment unavailable')
    return ['/d', '/u', '/c', 'call "' + target[0] + '" -no_logo -arch=arm64 -host_arch=arm64 >nul && set']
