"""Bound constructed ARM64 MSVC inputs, not evidence of actual invocation."""
from contextlib import ExitStack
import ntpath
import re
import windows_reader_msvc_construct as construct
import windows_reader_msvc_selection as selection


class BoundEnvironment:
    def __init__(self, rust_bin, *, discover, directories, image, data):
        self.stack = ExitStack()
        self.items = []
        self.rust_bin = rust_bin
        self.discover = discover
        try:
            self.vs = discover()
            self.roots = directories([self.vs, selection.SDK, selection.SYSTEM, rust_bin])
            self.stack.callback(self.roots.close)
            self.values = construct.construct(self.vs, rust_bin)
            selected = selection.select(self.values, self.vs, rust_bin)
            paths = []
            for group in selected['directories'].values():
                for path in group:
                    if path not in paths: paths.append(path)
            self.paths = directories(paths)
            self.stack.callback(self.paths.close)
            for index,path in enumerate((selected['compiler'], selected['linker'], ntpath.join(rust_bin,'rustc.exe'))):
                item = image(path, 'arm64')
                self.items.append(item); self.stack.callback(item.close)
                if index == 2:
                    if type(item.digest) is not str or not re.fullmatch(r'[0-9a-f]{64}',item.digest):
                        raise ValueError('toolchain unavailable')
                    self.rust_digest = item.digest
            for path in (ntpath.join(selected['requiredLibraries'][0], 'libcmt.lib'),
                         ntpath.join(selected['requiredLibraries'][1], 'kernel32.lib'),
                         ntpath.join(selected['requiredLibraries'][2], 'ucrt.lib')):
                item = data(path)
                self.items.append(item); self.stack.callback(item.close)
                if item._bytes(8) != b'!<arch>\n': raise ValueError('toolchain unavailable')
            self.verify()
        except BaseException as primary:
            try: self.stack.close()
            except BaseException as cleanup: raise primary from cleanup
            raise

    def verify(self):
        self.roots.verify(); self.paths.verify()
        for item in self.items: item.verify()
        if self.discover() != self.vs or construct.construct(self.vs,self.rust_bin) != self.values:
            raise ValueError('toolchain unavailable')
        self.roots.verify(); self.paths.verify()

    def close(self): self.stack.close()
