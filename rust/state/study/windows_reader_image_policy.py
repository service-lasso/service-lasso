"""Pure bounded host-image admission for generated reader test artifacts."""
import hashlib
import re
from prior_reader import admit_binary

MAX_IMAGE = 128 * 1024 * 1024

def validate(data, expected, machine):
    if (type(data) is not bytes or not 0 < len(data) <= MAX_IMAGE
            or type(expected) is not str or not re.fullmatch(r'[0-9a-f]{64}', expected)):
        raise ValueError('reader image unavailable')
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError('reader image unavailable')
    return admit_binary(data, 'win32', machine)
