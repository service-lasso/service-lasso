"""Construct only the generated trial's necessary Windows environment."""
from pathlib import Path
import stat

ALLOWED = {'SYSTEMROOT', 'WINDIR', 'COMSPEC', 'PATHEXT', 'PATH', 'SYSTEMDRIVE',
           'PROGRAMFILES', 'PROGRAMFILES(X86)', 'PROGRAMDATA', 'PROCESSOR_ARCHITECTURE',
           'NUMBER_OF_PROCESSORS', 'VCINSTALLDIR', 'VCTOOLSINSTALLDIR', 'VSINSTALLDIR',
           'WINDOWSSDKDIR', 'WINDOWSSDKVERSION', 'UNIVERSALCRTSDKDIR', 'UCRTVERSION',
           'INCLUDE', 'LIB', 'LIBPATH', 'VSCMD_ARG_TGT_ARCH', 'VSCMD_ARG_HOST_ARCH'}


def verify_ancestors(root):
    root = Path(root)
    if not root.is_absolute(): raise ValueError('cargo environment unavailable')
    for parent in (root, *root.parents):
        directory = parent / '.cargo'
        try:
            info = directory.lstat()
        except FileNotFoundError:
            continue
        except OSError:
            raise ValueError('cargo environment unavailable') from None
        if (not stat.S_ISDIR(info.st_mode) or stat.S_ISLNK(info.st_mode)
                or getattr(info, 'st_file_attributes', 0) & 0x400):
            raise ValueError('cargo environment unavailable')
        for name in ('config', 'config.toml'):
            try:
                (directory / name).lstat()
            except FileNotFoundError:
                continue
            except OSError:
                raise ValueError('cargo environment unavailable') from None
            raise ValueError('cargo environment unavailable')


def build(inherited, root, compiler):
    root, compiler = Path(root), Path(compiler)
    if not root.is_absolute() or not compiler.is_absolute() or not root.is_dir():
        raise ValueError('cargo environment unavailable')
    result, seen = {}, set()
    for key, value in inherited.items():
        normalized = key.upper()
        if normalized not in ALLOWED: continue
        if normalized in seen or type(value) is not str: raise ValueError('cargo environment unavailable')
        seen.add(normalized)
        result[key] = value
    if not {'PATH', 'SYSTEMROOT'} <= seen: raise ValueError('cargo environment unavailable')
    home, temp, appdata, cargo_home = (root / name for name in ('home', 'temp', 'appdata', 'cargo-home'))
    for path in (home, temp, appdata, cargo_home): path.mkdir(mode=0o700)
    result.update(HOME=str(home), USERPROFILE=str(home), TEMP=str(temp), TMP=str(temp),
                  APPDATA=str(appdata), LOCALAPPDATA=str(appdata), CARGO_HOME=str(cargo_home), RUSTC=str(compiler))
    return result
