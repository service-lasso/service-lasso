"""Closed native-toolchain environment observations, never environment values."""
import json
import os
import shutil
import stat


def collect(env, allowed, which=shutil.which, stat_path=os.stat):
    try: link = 'found' if which('link.exe', path=env.get('PATH', '') if 'PATH' in allowed else '') else 'not-found'
    except (OSError, ValueError): link = 'unavailable'
    def directory(name):
        value = env.get(name)
        if not value: return 'unset'
        try: info = stat_path(value)
        except FileNotFoundError: return 'not-found'
        except (OSError, ValueError): return 'unavailable'
        return 'directory' if stat.S_ISDIR(info.st_mode) else 'not-directory'
    def passed(name): return 'set' if name in allowed and env.get(name) else 'unset'
    return {'schema': 'service-lasso.linker-prerequisites.v1', 'qualified': False,
            'prerequisitePathLinkSearch': link, 'runnerVcToolsDirectory': directory('VCToolsInstallDir'),
            'runnerWindowsSdkDirectory': directory('WindowsSdkDir'),
            'runnerLibraryEnv': 'set' if env.get('LIB') else 'unset',
            'buildVcToolsEnv': passed('VCToolsInstallDir'),
            'buildWindowsSdkEnv': passed('WindowsSdkDir'), 'buildLibraryEnv': passed('LIB')}

if __name__ == '__main__':
    from windows_reader_fixture_build import ENVIRONMENT
    print(json.dumps(collect(os.environ, ENVIRONMENT), sort_keys=True))
