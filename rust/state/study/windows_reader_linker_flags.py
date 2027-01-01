"""Fixed linker-related text observations; never return tool output or paths."""
import re

PATTERNS = {
    'linker-tool-missing': (b'linker `link.exe` not found', b'link.exe is not recognized', b"'link.exe' is not recognized", b'failed to execute linker'),
    'linker-invocation-failed': (re.compile(rb'error: linking with `[^`\r\n]{1,512}` failed'), b'linker command failed'),
    'missing-library-or-input': (re.compile(rb'\blnk(?:1104|1181)\b'), b'cannot open input file'),
    'architecture-mismatch': (re.compile(rb'\blnk1112\b'), b'conflicts with target machine type'),
    'unresolved-symbol': (re.compile(rb'\blnk(?:2001|2019|1120)\b'),),
    'lnk1104': (re.compile(rb'\blnk1104\b'),),
    'lnk1181': (re.compile(rb'\blnk1181\b'),),
    'lnk1112': (re.compile(rb'\blnk1112\b'),),
    'lnk2019': (re.compile(rb'\blnk2019\b'),),
    'lnk2001': (re.compile(rb'\blnk2001\b'),),
    'lnk1120': (re.compile(rb'\blnk1120\b'),),
    'generic-compile-summary': (b'error: could not compile',),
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
