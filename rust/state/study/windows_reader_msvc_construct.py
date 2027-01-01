"""Construct fixed native ARM64 toolchain paths; caller must hold all inputs."""
import ntpath
import os
import re
import stat
import windows_reader_msvc_environment as environment
from windows_reader_msvc_discovery import ROOTS
from windows_reader_msvc_selection import SDK, SYSTEM

VERSION = re.compile(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2,3}')


def latest(root, listdir=os.listdir, lstat=os.lstat):
    def scan():
        names = listdir(root)
        if len(names) > 128: raise ValueError('toolchain unavailable')
        values=[]
        for name in names:
            if not isinstance(name, str): raise ValueError('toolchain unavailable')
            if not VERSION.fullmatch(name): continue
            path=ntpath.join(root,name)
            try: row=lstat(path)
            except OSError: raise ValueError('toolchain unavailable') from None
            if not stat.S_ISDIR(row.st_mode) or getattr(row,'st_file_attributes',0) & 0x400:
                raise ValueError('toolchain unavailable')
            values.append((tuple(int(part) for part in name.split('.')),name))
        if not values or len(values) != len(set(values)):
            raise ValueError('toolchain unavailable')
        return sorted(values)
    first=scan()
    if scan()!=first: raise ValueError('toolchain unavailable')
    return first[-1][1]


def construct(vs_root, rust_bin, listdir=os.listdir, lstat=os.lstat):
    vs=environment.paths(vs_root); rust=environment.paths(rust_bin)
    if (len(vs)!=1 or len(rust)!=1 or
            vs[0] not in {ntpath.normcase(ntpath.normpath(root)) for root in ROOTS}):
        raise ValueError('toolchain unavailable')
    vc_base=ntpath.join(vs[0],'vc','tools','msvc')
    sdk_lib=ntpath.join(SDK,'lib')
    vc_version=latest(vc_base,listdir,lstat); sdk_version=latest(sdk_lib,listdir,lstat)
    vc=ntpath.join(vc_base,vc_version); native=ntpath.join(vc,'bin','hostarm64','arm64')
    lib=[ntpath.join(vc,'lib','arm64'),ntpath.join(sdk_lib,sdk_version,'um','arm64'),
         ntpath.join(sdk_lib,sdk_version,'ucrt','arm64')]
    include=[ntpath.join(vc,'include'),ntpath.join(SDK,'include',sdk_version,'ucrt'),
             ntpath.join(SDK,'include',sdk_version,'shared'),ntpath.join(SDK,'include',sdk_version,'um')]
    path=[native,rust[0],ntpath.join(SYSTEM,'system32'),SYSTEM]
    # This is a constructed allowlist; names are not emitted to a receipt.
    return {'PATH':';'.join(path),'INCLUDE':';'.join(include),'LIB':';'.join(lib),
            'LIBPATH':lib[0],'VCTOOLSINSTALLDIR':vc,'WINDOWSSDKDIR':SDK,
            'WINDOWSSDKVERSION':sdk_version+'\\','VSCMD_ARG_HOST_ARCH':'arm64',
            'VSCMD_ARG_TGT_ARCH':'arm64'}


def compose(inherited, allowed, values):
    """Pass only the prior safe fields and the constructed toolchain values."""
    if (type(values) is not dict or set(values) != environment.REQUIRED
            or any(type(value) is not str for value in values.values())):
        raise ValueError('toolchain unavailable')
    normalized = {}
    allowed_upper = {key.upper() for key in allowed}
    for key,value in inherited.items():
        if not isinstance(key, str): raise ValueError('toolchain unavailable')
        upper = key.upper()
        if upper not in allowed_upper: continue
        if upper in normalized or not isinstance(value, str): raise ValueError('toolchain unavailable')
        normalized[upper] = value
    normalized.update(values)
    return normalized
