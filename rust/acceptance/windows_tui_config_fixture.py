"""Prepare only an exclusive generated parent for the client's own leaf."""
from pathlib import Path
import stat


def leaf_state(parent):
    try:
        info = (Path(parent) / 'service-lasso-tui').lstat()
    except FileNotFoundError:
        return 'absent'
    except OSError:
        return 'unavailable'
    if (stat.S_ISDIR(info.st_mode) and not stat.S_ISLNK(info.st_mode)
            and not (getattr(info, 'st_file_attributes', 0) & 0x400)):
        return 'directory'
    return 'other'


def prepare(home):
    home = Path(home)
    if not home.is_absolute() or not home.is_dir() or home.is_symlink():
        raise ValueError('generated config unavailable')
    parent = home / 'tui-config'
    parent.mkdir(mode=0o700)
    if leaf_state(parent) != 'absent': raise ValueError('generated config unavailable')
    return parent
