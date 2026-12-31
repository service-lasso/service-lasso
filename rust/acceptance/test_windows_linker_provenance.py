"""Fixed tool-version parsing controls; no native qualification."""
import unittest
from windows_linker_provenance import compiler_version, linker_version


class Provenance(unittest.TestCase):
    def test_exact_native_host_and_unambiguous_versions(self):
        triple = "aarch64-pc-windows-msvc"
        raw = ("release: 1.100.0\r\ncommit-hash: " + "a"*40 + "\r\nhost: " + triple + "\r\n").encode()
        self.assertEqual(compiler_version(raw, triple)["release"], "1.100.0")
        self.assertEqual(linker_version(b"LLD 20.1.8 (compatible)\r\n", b""), "20.1.8")
        for invalid in (raw + b"host: duplicate\n", raw.replace(triple.encode(), b"x86_64-pc-windows-msvc"),
                        raw.replace(b"a"*40, b"private")):
            with self.assertRaises(ValueError): compiler_version(invalid, triple)
        with self.assertRaises(ValueError): linker_version(b"LLD 20.1.8\nLLD 21.0.0\n", b"")

class LinkerAdmission(unittest.TestCase):
    def test_closed_attribution_at_each_boundary(self):
        from contextlib import nullcontext
        from pathlib import Path
        import tempfile
        from unittest.mock import patch
        import windows_linker_provenance as p
        class Held:
            def verify(self): pass
        held = Held()
        fixture_root = Path(tempfile.gettempdir()).resolve()
        version = ("release: 1.0.0\ncommit-hash: " + "a"*40 + "\nhost: x86_64-pc-windows-msvc\n").encode()
        for detail in ("path", "directory", "file", "image-read", "empty-image", "over-limit", "native-image"):
            with self.subTest(detail=detail):
                calls = {"path": 0, "directory": 0, "file": 0, "image": 0}
                def local(_):
                    calls["path"] += 1
                    if detail == "path" and calls["path"] == 2: raise ValueError("private path")
                def chain(*_):
                    calls["directory"] += 1
                    if detail == "directory" and calls["directory"] == 2: raise ValueError("private directory")
                    return held, [held]
                def file_handle(*_):
                    calls["file"] += 1
                    if detail == "file" and calls["file"] == 2: raise ValueError("private file")
                    return nullcontext(held)
                def image(*_):
                    calls["image"] += 1
                    if calls["image"] == 2:
                        if detail == "image-read": raise OSError("private file")
                        raise p.ImageAdmissionFailure(detail)
                    return b"compiler"
                with patch.object(p, "local_drive", side_effect=local), patch.object(p, "hold_directory_chain", side_effect=chain), patch.object(p, "HeldPath", side_effect=file_handle), patch.object(p, "file_bytes", side_effect=image), patch.object(p.windows_owned_build, "run", side_effect=[version, str(fixture_root).encode("utf-8")]):
                    with self.assertRaises(p.ProvenanceFailure) as cm:
                        p.acquire('/compiler', 'win32-x64', '/fixture', {})
                self.assertEqual((cm.exception.stage, cm.exception.detail), ("linker-chain", detail))
                self.assertNotIn('private', str(cm.exception))

    def test_size_and_native_failures_are_distinct(self):
        from unittest.mock import patch
        from pathlib import Path
        import tempfile
        import windows_linker_provenance as p
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / 'tool'
            with patch.object(p, 'LIMIT', 3):
                for data, detail in [(b'', 'empty-image'), (b'1234', 'over-limit')]:
                    path.write_bytes(data)
                    with self.assertRaises(p.ImageAdmissionFailure) as cm: p.file_bytes(path, 'win32-x64')
                    self.assertEqual(cm.exception.detail, detail)
                path.write_bytes(b'123')
                with patch.object(p.inputs, 'native', side_effect=ValueError('private')):
                    with self.assertRaises(p.ImageAdmissionFailure) as cm: p.file_bytes(path, 'win32-x64')
                self.assertEqual(cm.exception.detail, 'native-image')


if __name__ == "__main__": unittest.main()
