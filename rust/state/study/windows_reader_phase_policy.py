"""Closed response and snapshot comparisons for generated reader phases."""
from prior_reader import PHASES

OPEN = frozenset(('ordinary', 'candidate', 'staged-journal', 'partial-journal'))
REMOVE = OPEN - {'ordinary'}
CANDIDATE = '.service-lasso/native-state/candidate.json'
PARENT = '.service-lasso/native-state'
ERRORS = frozenset((b'invalid or corrupt state', b'unsupported schema'))
OPEN_OUTPUT = b'["Missing","Missing","Missing","Missing","Missing"]'


def response(phase, code, stdout, stderr):
    if phase not in PHASES or type(code) is not int or not isinstance(stdout, bytes) or not isinstance(stderr, bytes):
        raise ValueError('reader response unavailable')
    if len(stdout) > 4096 or len(stderr) > 4096:
        raise ValueError('reader response unavailable')
    if phase in OPEN:
        if code != 0 or stderr or stdout not in (OPEN_OUTPUT + b'\n', OPEN_OUTPUT + b'\r\n'):
            raise ValueError('reader response unavailable')
        return 'opened'
    if code != 1 or stdout or stderr not in {message + ending for message in ERRORS for ending in (b'\n', b'\r\n')}:
        raise ValueError('reader response unavailable')
    return 'refused'


def snapshots(phase, before, after):
    if phase not in PHASES or type(before) is not dict or type(after) is not dict:
        raise ValueError('snapshot unavailable')
    if phase not in REMOVE:
        if before != after: raise ValueError('snapshot changed')
        return
    if CANDIDATE not in before or CANDIDATE in after or PARENT not in before or PARENT not in after:
        raise ValueError('snapshot changed')
    left, right = dict(before), dict(after)
    del left[CANDIDATE]
    b, a = left[PARENT], right[PARENT]
    if (type(b) not in (tuple, list) or type(a) not in (tuple, list) or len(b) != 4 or len(a) != 4
            or b[0] != 'directory' or a[0] != 'directory' or len(b[1]) != 9 or len(a[1]) != 9):
        raise ValueError('snapshot unavailable')
    # Deleting the candidate may update only its containing directory's write time.
    normalized = list(a); normalized[1] = tuple(a[1][:7]) + tuple(b[1][7:])
    right[PARENT] = tuple(normalized)
    if left != right: raise ValueError('snapshot changed')
