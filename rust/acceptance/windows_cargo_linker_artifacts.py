"""Bind one generated native object to its archive without exporting paths."""
from contextlib import ExitStack
from pathlib import Path

from windows_cargo_linker_coff import LIMIT, inspect_archive
from windows_signed_cargo_identity import HeldPath, hold_directory_chain


def read_bounded(path):
    with path.open('rb') as source:
        value = source.read(LIMIT + 1)
    if not value or len(value) > LIMIT: raise ValueError('generated artifact unavailable')
    return value


def inspect(root, host):
    root = Path(root)
    if not root.is_absolute(): raise ValueError('generated artifact unavailable')
    archives = list(root.glob('*/build/native_archive_observation-*/out/generated_probe.lib'))
    if len(archives) != 1: raise ValueError('generated artifact unavailable')
    archive = archives[0]
    objects = list(archive.parent.glob('*.o'))
    if not 1 <= len(objects) <= 128: raise ValueError('generated artifact unavailable')
    with ExitStack() as stack:
        _, chain = hold_directory_chain(stack, archive.parent)
        held = [stack.enter_context(HeldPath(path, False)) for path in [archive, *objects]]
        raw = read_bounded(archive)
        values = []
        total = len(raw)
        for path in objects:
            value = read_bounded(path)
            total += len(value)
            if total > 32 * 1024 * 1024: raise ValueError('generated artifact unavailable')
            values.append(value)
        matches = []
        for value in values:
            try: matches.append(inspect_archive(raw, value, host))
            except ValueError: pass
        if len(matches) != 1: raise ValueError('generated artifact unavailable')
        for item in (*chain, *held): item.verify()
        if read_bounded(archive) != raw or any(read_bounded(path) != value for path, value in zip(objects, values)):
            raise ValueError('generated artifact unavailable')
        return matches[0]
