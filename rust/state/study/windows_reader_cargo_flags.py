"""Closed observations of fixed Cargo/rustc text; these are not causes."""
import re

PATTERNS = {
    'compile-summary': (b'error: could not compile',),
    'rustc-coded': (re.compile(rb'error\[e[0-9]{4}\]'),),
    'build-script': (b'failed to run custom build command', b'build script failed'),
    'linker': (b'linker `link.exe` not found', b'linking with `', b'linker command failed'),
    'toolchain': (b'target may not be installed', b"can't find crate for", b'could not execute process', b'toolchain is not installed'),
    'dependency': (b'failed to download', b'failed to get `', b'failed to fetch', b'could not resolve host', b'network failure'),
    'filesystem': (b'access is denied', b'permission denied', b'no space left on device', re.compile(rb'os error (?:2|3|5|32)\b')),
}

def unavailable(): return {name: None for name in PATTERNS}

def observe(data):
    if not isinstance(data, bytes) or len(data) > 262144: return unavailable()
    try: data.decode('utf-8', errors='strict')
    except UnicodeDecodeError: return unavailable()
    data = data.lower()
    return {name: any((pattern.search(data) is not None if hasattr(pattern, 'search') else pattern in data)
                      for pattern in patterns) for name, patterns in PATTERNS.items()}

def valid(value):
    return (type(value) is dict and set(value) == set(PATTERNS)
            and (all(type(flag) is bool for flag in value.values()) or
                 all(flag is None for flag in value.values())))
