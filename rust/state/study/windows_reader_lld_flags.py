"""Fixed observations in complete generated-build stderr, never causal claims."""
import re

PATTERNS = {
    'unknown-codegen-option': re.compile(rb'(?m)^error: unknown codegen option:'),
    'invalid-linker-flavor': re.compile(rb'(?m)^error: (?:unknown|invalid) linker flavor'),
    'target-specification': re.compile(rb'(?m)^error: error loading target specification:'),
    'missing-target-crate': re.compile(rb"(?m)^error(?:\[e[0-9]{4}\])?: can't find crate for "),
    'linker-not-found': re.compile(rb'(?m)^error: linker `[^`\r\n]{1,128}` not found'),
    'linker-execution': re.compile(rb'(?m)^error: could not exec the linker'),
}


def unavailable():
    return {name: None for name in PATTERNS}


def observe(data):
    if not isinstance(data, bytes) or len(data) > 262144 or (data and not data.endswith(b'\n')):
        return unavailable()
    try:
        data.decode('utf-8', errors='strict')
    except UnicodeDecodeError:
        return unavailable()
    data = data.lower().replace(b'\r\n', b'\n')
    return {name: bool(pattern.search(data)) for name, pattern in PATTERNS.items()}


def valid(value):
    return (type(value) is dict and set(value) == set(PATTERNS)
            and (all(type(flag) is bool for flag in value.values())
                 or all(flag is None for flag in value.values())))
