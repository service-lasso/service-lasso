"""Hold a generated native rust-lld copy; selection is not invocation proof."""
from contextlib import ExitStack
import hashlib
import ntpath
import os
from pathlib import Path


def copy_linker(rust_bin, scratch, directories, image, writer_identity):
    """Return a held source, fresh held copy and held chain until close."""
    stack = ExitStack()
    try:
        rust_bin = str(rust_bin)
        root = Path(scratch) / 'rl5-held-lld'
        if not Path(scratch).is_absolute() or not ntpath.isabs(rust_bin) or root.exists():
            raise ValueError('linker copy unavailable')
        source = ntpath.join(ntpath.dirname(rust_bin), 'lib', 'rustlib',
                             'aarch64-pc-windows-msvc', 'bin', 'rust-lld.exe')
        held_source = image(source, 'arm64')
        stack.callback(held_source.close)
        held_source.verify()
        data = held_source._bytes(held_source.identity[4])
        if hashlib.sha256(data).hexdigest() != held_source.digest:
            raise ValueError('linker copy unavailable')
        root.mkdir(mode=0o700)
        chain = directories([str(root)])
        stack.callback(chain.close)
        chain.verify()
        path = root / 'lld-link.exe'
        with path.open('xb') as writer:
            writer.write(data)
            writer.flush()
            os.fsync(writer.fileno())
            identity = writer_identity(writer)
        chain.verify()
        held_copy = image(str(path), 'arm64')
        stack.callback(held_copy.close)
        if held_copy.identity[:2] != identity[:2] or held_copy.identity[:2] == held_source.identity[:2]:
            raise ValueError('linker copy unavailable')
        if held_copy.digest != held_source.digest:
            raise ValueError('linker copy unavailable')
        def verify():
            held_source.verify(); chain.verify(); held_copy.verify()
            if held_source._bytes(held_source.identity[4]) != data or held_copy._bytes(held_copy.identity[4]) != data:
                raise ValueError('linker copy unavailable')
            held_source.verify(); chain.verify(); held_copy.verify()
        verify()
        return stack, path, held_copy.digest, verify
    except BaseException as primary:
        try:
            stack.close()
        except BaseException as cleanup:
            raise primary from cleanup
        raise
