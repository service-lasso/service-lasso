"""Hold a distinct byte-identical MSVC-flavor name for generated tests."""
from contextlib import ExitStack
import hashlib
import os
from pathlib import Path

from windows_linker_provenance import file_bytes, linker_version
from windows_signed_cargo_identity import HeldPath, hold_directory_chain, writer_identity


class Copy:
    def __init__(self, root, host, provenance, runner, cwd, env):
        self.stack=ExitStack();self.host=host;self.provenance=provenance
        self.path=Path(root)/'lld-link.exe';self.handle=None
        try:
            root=Path(root)
            if not root.is_absolute() or root.exists(): raise ValueError('linker copy unavailable')
            root.mkdir(mode=0o700)
            _,self.chain=hold_directory_chain(self.stack,root)
            for held in provenance['handles']:held.verify()
            source=file_bytes(provenance['linker'],host,linker=True)
            if source!=provenance['linkerBytes']:raise ValueError('linker copy unavailable')
            with self.path.open('xb') as output:
                output.write(source);output.flush();os.fsync(output.fileno())
                written=writer_identity(output)
            self.handle=self.stack.enter_context(HeldPath(self.path,False))
            if self.handle.identity!=written or self.handle.identity==provenance['linkerHandle'].identity:
                raise ValueError('linker copy unavailable')
            self.sha256=hashlib.sha256(source).hexdigest()
            self.verify()
            stdout,stderr=runner([str(self.path),'--version'],cwd=cwd,env=env,timeout=30,capture_stderr=True)
            if linker_version(stdout,stderr)!=provenance['linkerVersion']:
                raise ValueError('linker copy unavailable')
            self.verify()
        except BaseException:
            self.stack.close()
            raise

    def verify(self):
        for held in (*self.provenance['handles'],*self.chain,self.handle):held.verify()
        source=file_bytes(self.provenance['linker'],self.host,linker=True)
        copy=file_bytes(self.path,self.host,linker=True)
        if source!=self.provenance['linkerBytes'] or copy!=source:
            raise ValueError('linker copy unavailable')

    def close(self):self.stack.close()
