"""Bind one generated native object to its archive without exporting paths."""
from contextlib import ExitStack
from pathlib import Path

from windows_cargo_linker_coff import LIMIT, inspect_archive
from windows_signed_cargo_identity import HeldPath, hold_directory_chain


STAGES = {'input', 'archive-discovery', 'object-discovery', 'directory-hold', 'file-hold',
          'archive-read', 'object-read', 'member-match', 'recheck', 'handle-close'}


class ArtifactFailure(ValueError):
    def __init__(self, stage, archive_glob='unavailable'):
        if stage not in STAGES: raise ValueError('generated artifact stage')
        if archive_glob not in {'zero', 'multiple', 'unavailable'}: raise ValueError('generated artifact count')
        super().__init__('generated artifact unavailable')
        self.stage = stage
        self.archive_glob = archive_glob


def read_bounded(path):
    with path.open('rb') as source:
        value = source.read(LIMIT + 1)
    if not value or len(value) > LIMIT: raise ValueError('generated artifact unavailable')
    return value


def inspect(root, host, output=None):
    stage = 'input'
    archive_glob = 'unavailable'
    try:
        root = Path(root)
        if not root.is_absolute(): raise ValueError('generated artifact unavailable')
        stage = 'archive-discovery'
        if output is None:
            archives = list(root.glob('*/build/native_archive_observation-*/out/generated_probe.lib'))
        else:
            output = Path(output)
            if not output.is_absolute() or '..' in output.parts or output.name.casefold() != 'out':
                raise ValueError('generated artifact unavailable')
            try: output.relative_to(root)
            except ValueError: raise ValueError('generated artifact unavailable') from None
            archives = [output / 'generated_probe.lib']
        if len(archives) != 1:
            # pathlib wildcard traversal can suppress directory scan errors;
            # no observed matches therefore cannot establish absence.
            archive_glob = 'unavailable' if not archives else 'multiple'
            raise ValueError('generated artifact unavailable')
        archive = archives[0]
        stage = 'object-discovery'
        objects = list(archive.parent.glob('*.o'))
        if not 1 <= len(objects) <= 128: raise ValueError('generated artifact unavailable')
        with ExitStack() as stack:
            stage = 'directory-hold'
            _, chain = hold_directory_chain(stack, archive.parent)
            stage = 'file-hold'
            held = [stack.enter_context(HeldPath(path, False)) for path in [archive, *objects]]
            stage = 'archive-read'
            raw = read_bounded(archive)
            stage = 'object-read'
            values = []
            total = len(raw)
            for path in objects:
                value = read_bounded(path)
                total += len(value)
                if total > 32 * 1024 * 1024: raise ValueError('generated artifact unavailable')
                values.append(value)
            stage = 'member-match'
            matches = []
            for value in values:
                try: matches.append(inspect_archive(raw, value, host))
                except ValueError: pass
            if len(matches) != 1: raise ValueError('generated artifact unavailable')
            stage = 'recheck'
            for item in (*chain, *held): item.verify()
            if read_bounded(archive) != raw or any(read_bounded(path) != value for path, value in zip(objects, values)):
                raise ValueError('generated artifact unavailable')
            stage = 'handle-close'
            return matches[0]
    except Exception:
        raise ArtifactFailure(stage, archive_glob) from None
