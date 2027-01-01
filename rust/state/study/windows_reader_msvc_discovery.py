"""Discover only a unique stock runner VS root; no PATH executable authority."""
import os
import stat

ROOTS = (
    r'C:\Program Files\Microsoft Visual Studio\18\Enterprise',
    r'C:\Program Files\Microsoft Visual Studio\2022\Enterprise',
    r'C:\Program Files\Microsoft Visual Studio\2022\BuildTools',
    r'C:\Program Files (x86)\Microsoft Visual Studio\2022\Enterprise',
    r'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools',
)


def discover(lstat=os.lstat):
    found=[]
    for path in ROOTS:
        try: row=lstat(path)
        except FileNotFoundError: continue
        except OSError: raise ValueError('toolchain unavailable') from None
        if not stat.S_ISDIR(row.st_mode) or getattr(row, 'st_file_attributes', 0) & 0x400:
            raise ValueError('toolchain unavailable')
        found.append(path)
    if len(found)!=1: raise ValueError('toolchain unavailable')
    return found[0]
