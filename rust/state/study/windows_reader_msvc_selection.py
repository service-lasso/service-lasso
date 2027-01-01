"""Select fixed-root native MSVC inputs; caller must hold and recheck all paths."""
import ntpath
import re
import windows_reader_msvc_environment as environment
from windows_reader_msvc_discovery import ROOTS

SDK = r'c:\program files (x86)\windows kits\10'
SYSTEM = r'c:\windows'


def select(values, vs_root, rust_bin):
    if type(values) is not dict or set(values) != environment.REQUIRED:
        raise ValueError('toolchain unavailable')
    vs = environment.paths(vs_root)
    rust = environment.paths(rust_bin)
    if (len(vs) != 1 or len(rust) != 1 or
            vs[0] not in {ntpath.normcase(ntpath.normpath(root)) for root in ROOTS}):
        raise ValueError('toolchain unavailable')
    vc = environment.paths(values['VCTOOLSINSTALLDIR'])
    sdk = environment.paths(values['WINDOWSSDKDIR'])
    if len(vc) != 1 or sdk != [SDK]: raise ValueError('toolchain unavailable')
    expected_parent = ntpath.join(vs[0], 'vc', 'tools', 'msvc')
    if (ntpath.dirname(vc[0]) != expected_parent or
            not re.fullmatch(r'[0-9]+(?:\.[0-9]+){2,3}', ntpath.basename(vc[0]))):
        raise ValueError('toolchain unavailable')
    selected, required = environment.select(values, [vs[0], SDK, SYSTEM, rust[0]])
    native_bin = ntpath.join(vc[0], 'bin', 'hostarm64', 'arm64')
    return {'directories': selected, 'requiredLibraries': required,
            'compiler': ntpath.join(native_bin, 'cl.exe'),
            'linker': ntpath.join(native_bin, 'link.exe')}
