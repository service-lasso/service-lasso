import unittest
from pathlib import Path

from windows_compiler_witness import matches


class CompilerWitness(unittest.TestCase):
    def test_exact_single_compiler_invocation(self):
        source = Path("/fixture/api/tests/windows_update.rs")
        paths = {"lasso-api": Path("/fixture/target/lasso-api.exe"),
                 "lasso-gateway": Path("/fixture/target/lasso-gateway.exe")}
        line = (f" Running `CARGO=x CARGO_MANIFEST_DIR={source.parent.parent} "
                f"CARGO_BIN_EXE_lasso-api={paths['lasso-api']} "
                f"CARGO_BIN_EXE_lasso-gateway={paths['lasso-gateway']} "
                "rustc --crate-name windows_update tests/windows_update.rs --test --edition=2021`\n").encode()
        self.assertTrue(matches(line, source, paths))
        for bad in (b"", line + line,
                    line.replace(b"rustc --crate-name", b"CARGO_BIN_EXE_lasso-api=/foreign rustc --crate-name"),
                    line.replace(b"lasso-api.exe", b"other.exe"),
                    line.replace(b"tests/windows_update.rs", b"tests/other.rs"),
                    line.replace(b"--test", b"--bin")):
            self.assertFalse(matches(bad, source, paths))
        self.assertFalse(matches(line, Path("/fixture with space/api/tests/windows_update.rs"), paths))


if __name__ == "__main__":
    unittest.main()
