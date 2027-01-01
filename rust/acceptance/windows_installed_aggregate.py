"""Require both native host and package chains; never qualify a partial run."""
import os

KEYS = ('HOST_X64', 'HOST_ARM64', 'PACKAGES_X64', 'PACKAGES_ARM64')


def accepted(environment):
    return all(environment.get(key) == 'success' for key in KEYS)


if __name__ == '__main__':
    if not accepted(os.environ):
        raise SystemExit('Both native installed chains are required')
    print('Both native installed chains passed')
