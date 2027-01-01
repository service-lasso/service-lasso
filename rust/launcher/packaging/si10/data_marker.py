"""Held generated service-data identity/content for SI-10; not yet run."""
import os
from pathlib import Path
import re


def _identity(info):
    return info.st_dev, info.st_ino


class DataMarker:
    def __init__(self, home, generation):
        if not isinstance(generation, str) or not re.fullmatch('[0-9a-f]{64}', generation):
            raise ValueError('service_generation_unavailable')
        self.directory = Path(home)/'workspace/.service-lasso/native-state/services/run/demo'/generation/'data'
        self.dirfd = os.open(self.directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        self.filefd = None
        self.name = 'si10-generated-marker'
        self.content = os.urandom(32)
        try:
            self.filefd = os.open(self.name, os.O_RDWR | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
                                  0o600, dir_fd=self.dirfd)
            if os.write(self.filefd, self.content) != len(self.content):
                raise ValueError('marker_write_unavailable')
            os.fsync(self.filefd)
            self.dir_identity = _identity(os.fstat(self.dirfd))
            self.file_identity = _identity(os.fstat(self.filefd))
            self.verify()
        except BaseException:
            self.close()
            raise

    def verify(self):
        if self.filefd is None:
            raise ValueError('marker_closed')
        named_dir = os.stat(self.directory, follow_symlinks=False)
        held_dir = os.fstat(self.dirfd)
        named_file = os.stat(self.name, dir_fd=self.dirfd, follow_symlinks=False)
        held_file = os.fstat(self.filefd)
        if (_identity(named_dir) != self.dir_identity or _identity(held_dir) != self.dir_identity or
                _identity(named_file) != self.file_identity or _identity(held_file) != self.file_identity or
                os.pread(self.filefd, len(self.content) + 1, 0) != self.content):
            raise ValueError('service_data_changed')

    def close(self):
        if self.filefd is not None:
            os.close(self.filefd)
            self.filefd = None
        if self.dirfd is not None:
            os.close(self.dirfd)
            self.dirfd = None
