"""Classify fixed text observations without returning Cargo output."""
PATTERNS = {
    'text-linker-not-found': b'error: linker `link.exe` not found',
    'text-download-failed': b'failed to download',
    'text-build-script-failed': b'error: failed to run custom build command',
    'text-compile-failed': b'error: could not compile',
}

def classify(data):
    if not isinstance(data, bytes) or len(data) > 262144:
        return 'unavailable'
    try: data.decode('utf-8', errors='strict')
    except UnicodeDecodeError: return 'unavailable'
    matches = [name for name, pattern in PATTERNS.items() if pattern in data]
    if len(matches) > 1: return 'multiple'
    return matches[0] if matches else 'other'
