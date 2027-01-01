"""Proposed private network namespace; do not invoke before exact review.

The calling process must be single-threaded and continue as the second owner
controller. No host interfaces or routes are modified.
"""
import ctypes
import fcntl
import os
from pathlib import Path
import socket
import struct

CLONE_NEWUSER = 0x10000000
CLONE_NEWNET = 0x40000000
SIOCGIFFLAGS = 0x8913
SIOCSIFFLAGS = 0x8914
IFF_UP = 1
CAP_VERSION_3 = 0x20080522
PR_SET_NO_NEW_PRIVS = 38


class CapHeader(ctypes.Structure):
    _fields_ = [('version', ctypes.c_uint32), ('pid', ctypes.c_int)]


class CapData(ctypes.Structure):
    _fields_ = [('effective', ctypes.c_uint32), ('permitted', ctypes.c_uint32),
                ('inheritable', ctypes.c_uint32)]


def _write(path, value):
    with open(path, 'w', encoding='ascii') as out:
        out.write(value)


def _interfaces():
    lines = Path('/proc/net/dev').read_text().splitlines()[2:]
    return {line.split(':', 1)[0].strip() for line in lines if ':' in line}


def _no_external_routes(rows, rows6):
    # Fail closed on malformed or non-loopback entries in either family.
    if not rows or not rows[0].startswith('Iface'):
        return False
    for line in rows[1:]:
        fields = line.split()
        if len(fields) != 11 or fields[0] != 'lo':
            return False
        if any(len(fields[i]) != 8 or any(c not in '0123456789ABCDEFabcdef' for c in fields[i]) for i in (1, 2, 7)):
            return False
    for line in rows6:
        fields = line.split()
        if len(fields) != 10 or fields[-1] != 'lo':
            return False
        lengths = (32, 2, 32, 2, 32, 8, 8, 8, 8)
        if any(len(item) != size or any(c not in '0123456789ABCDEFabcdef' for c in item)
               for item, size in zip(fields[:-1], lengths)):
            return False
    return True


def _safe_exec_boundary(lines):
    expected = {'CapInh', 'CapPrm', 'CapEff', 'CapAmb', 'NoNewPrivs'}
    seen = {}
    for line in lines:
        key, separator, value = line.partition(':')
        if separator and key in expected:
            if key in seen:
                return False
            seen[key] = value.strip()
    return (set(seen) == expected and seen['NoNewPrivs'] == '1' and
            all(seen[key] and set(seen[key]) == {'0'} for key in expected - {'NoNewPrivs'}))


def drop_exec_privileges():
    """Irreversibly restrict this process before executing owner/client code."""
    libc = ctypes.CDLL(None, use_errno=True)
    header = CapHeader(CAP_VERSION_3, 0)
    data = (CapData * 2)()
    if libc.capset(ctypes.byref(header), ctypes.byref(data)) != 0:
        raise OSError(ctypes.get_errno(), 'capability_drop_unavailable')
    if libc.prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0:
        raise OSError(ctypes.get_errno(), 'no_new_privileges_unavailable')
    if not _safe_exec_boundary(Path('/proc/self/status').read_text().splitlines()):
        raise ValueError('exec_boundary_unavailable')


def enter_loopback_only():
    """Inside the reviewed private user namespace, enter an isolated netns."""
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.unshare(CLONE_NEWNET) != 0:
        raise OSError(ctypes.get_errno(), 'network_namespace_unavailable')
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as control:
        current = fcntl.ioctl(control, SIOCGIFFLAGS, struct.pack('16sH14x', b'lo', 0))
        flags = struct.unpack('16sH14x', current)[1]
        fcntl.ioctl(control, SIOCSIFFLAGS, struct.pack('16sH14x', b'lo', flags | IFF_UP))
        checked = fcntl.ioctl(control, SIOCGIFFLAGS, struct.pack('16sH14x', b'lo', 0))
        if not struct.unpack('16sH14x', checked)[1] & IFF_UP:
            raise ValueError('loopback_unavailable')
    drop_exec_privileges()
    if (_interfaces() != {'lo'} or
            not _no_external_routes(Path('/proc/net/route').read_text().splitlines(),
                                    Path('/proc/net/ipv6_route').read_text().splitlines())):
        raise ValueError('network_boundary_unavailable')
