"""Run a generated fixture build under an owned Job; no source claim here."""
import os
from pathlib import Path
import platform
import stat
import subprocess
import time

from windows_reader_cleanup import settle
from windows_reader_image import HeldImage
from windows_reader_job import OwnedJob, remaining

ENVIRONMENT = ('SystemRoot','WINDIR','PATH','USERPROFILE','RUSTUP_HOME','RUSTUP_TOOLCHAIN',
               'ProgramFiles','ProgramFiles(x86)','ProgramW6432','PROCESSOR_ARCHITECTURE','ComSpec')

def refuse_ancestor_config(source):
    for ancestor in (source, *source.parents):
        directory = ancestor / '.cargo'
        try:
            info = directory.lstat()
        except FileNotFoundError:
            continue
        if (not stat.S_ISDIR(info.st_mode) or stat.S_ISLNK(info.st_mode)
                or getattr(info, 'st_file_attributes', 0) & 0x400):
            raise ValueError('cargo configuration unavailable')
        for name in ('config','config.toml'):
            try:
                (directory / name).lstat()
            except FileNotFoundError:
                continue
            raise ValueError('cargo configuration unavailable')

def refuse_cargo_home_config(home):
    info = home.lstat()
    if (not stat.S_ISDIR(info.st_mode) or stat.S_ISLNK(info.st_mode)
            or getattr(info, 'st_file_attributes', 0) & 0x400):
        raise ValueError('cargo configuration unavailable')
    for name in ('config','config.toml'):
        try:
            (home / name).lstat()
        except FileNotFoundError:
            continue
        raise ValueError('cargo configuration unavailable')

def build(source, target, build_dir, cargo, cargo_digest, cargo_home, scratch, timeout=600):
    mark("config-enter")
    paths = tuple(Path(p) for p in (source,target,build_dir,cargo,cargo_home,scratch))
    source,target,build_dir,cargo,cargo_home,scratch=paths
    if (any(not p.is_absolute() for p in paths) or not source.is_dir() or not scratch.is_dir()
            or scratch.is_symlink() or target.parent.resolve(strict=True) != scratch.resolve(strict=True)
            or build_dir.parent.resolve(strict=True) != scratch.resolve(strict=True)
            or cargo_home.parent.resolve(strict=True) != scratch.resolve(strict=True)
            or target == build_dir or target.exists() or build_dir.exists()):
        raise ValueError('fixture build unavailable')
    machine=platform.machine().lower()
    if machine not in ('amd64','x86_64','arm64','aarch64'):
        raise ValueError('fixture build unavailable')
    refuse_ancestor_config(source)
    refuse_cargo_home_config(cargo_home)
    env={key:os.environ[key] for key in ENVIRONMENT if key in os.environ}
    env.update(CARGO_HOME=str(cargo_home), CARGO_TARGET_DIR=str(target),
               CARGO_BUILD_BUILD_DIR=str(build_dir), CARGO_INCREMENTAL='0',
               TEMP=str(scratch), TMP=str(scratch))
    mark("config-done")
    mark("image-enter")
    image=HeldImage(cargo,cargo_digest,machine)
    mark("image-done")
    job=None; observed=False
    deadline=time.monotonic()+timeout
    try:
        argv=[str(cargo),'build','--locked','--manifest-path',
              str(source/'rust/state/Cargo.toml'),'--bin','state-fixture']
        mark("spawn-enter")
        job=captured_job(argv,before_resume=image.bind_process,cwd=source,env=env,
                     stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
        mark("spawn-done")
        mark("wait-enter")
        if wait_observed(job.process, remaining(deadline))!=0:
            raise ValueError('fixture build unavailable')
        mark("wait-done")
        mark("job-empty-enter")
        job.wait_empty_until([job.bound],deadline)
        mark("job-empty-done")
        image.verify()
        refuse_ancestor_config(source)
        refuse_cargo_home_config(cargo_home)
        remaining(deadline)
        observed=True
    finally:
        try:
            mark("settlement-enter")
            if job is not None:
                settle(job,[job.bound],(lambda:remaining(deadline)) if observed else None)
            mark("settlement-done")
        finally:
            mark("image-close-enter")
            image.close()
            mark("image-close-done")
    remaining(deadline)
    output=target/'debug/state-fixture.exe'
    if not output.is_file() or output.is_symlink(): raise ValueError('fixture build unavailable')
    return output
