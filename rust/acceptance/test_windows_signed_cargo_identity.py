"""Held Cargo path identity and path-free environment relation controls."""
import os
from pathlib import Path
import tempfile
import unittest
from windows_signed_cargo_identity import BindingError, HeldPath, bind, component_shape, receipt, relationship, reported_parent_class, write_receipt


class CargoIdentity(unittest.TestCase):
    def test_held_directory_and_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve(); directory = root / "deps"; directory.mkdir()
            test = directory / "test.exe"; test.write_bytes(b"fixture")
            with HeldPath(directory, True) as first, HeldPath(directory, True) as second, HeldPath(test, False) as image:
                self.assertEqual(first.identity, second.identity)
                first.verify(); image.verify()
                if os.name == "nt":
                    self.assertEqual(test.read_bytes(), b"fixture")
                    with self.assertRaises(OSError) as denied:
                        test.unlink()
                    self.assertEqual(getattr(denied.exception, "winerror", None), 32)
                if os.name != "nt":
                    test.rename(directory / "old.exe")
                    test.write_bytes(b"fixture")
                    with self.assertRaises(ValueError): image.verify()
            if os.name == "nt":
                test.unlink()
                with HeldPath(directory, True):
                    with self.assertRaises(OSError) as denied:
                        directory.rename(root / "moved")
                    self.assertEqual(getattr(denied.exception, "winerror", None), 32)
                directory.rename(root / "moved")
            if os.name != "nt":
                (root / "link").symlink_to(directory, target_is_directory=True)
                with self.assertRaises(OSError): HeldPath(root / "link", True)

    def test_cargo_message_parent_must_match_expected_held_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve(); deps = root / "debug/deps"; deps.mkdir(parents=True)
            test = deps / "windows_update-01234567.exe"; test.write_bytes(b"fixture")
            stack, held, layout = bind(test, root)
            try:
                self.assertEqual(layout["cargoParent"], "same")
                for value in held: value.verify()
            finally:
                stack.close()
            different = root / "other"; different.mkdir()
            other = different / test.name; other.write_bytes(b"fixture")
            with self.assertRaises(BindingError) as caught: bind(other, root)
            self.assertEqual(str(caught.exception), "signed cargo directory divergence")
            self.assertEqual(caught.exception.layout["cargoParent"], "different")
            with self.assertRaises(BindingError) as caught: bind(deps / "missing.exe", root)
            self.assertEqual(str(caught.exception), "signed cargo image unavailable")
            native = root / "aarch64-pc-windows-msvc/debug/deps"; native.mkdir(parents=True)
            native_test = native / test.name; native_test.write_bytes(b"fixture")
            with self.assertRaises(BindingError) as caught: bind(native_test, root)
            self.assertEqual(caught.exception.layout["physicalParent"], "target-native-debug-deps")
            self.assertEqual(caught.exception.layout["physicalShape"], ["native-triple", "debug", "deps"])
            self.assertEqual(str(caught.exception), "signed cargo directory divergence")
            if os.name != "nt":
                link = root / "redirect"; link.symlink_to(root / "debug", target_is_directory=True)
                with self.assertRaises(BindingError) as caught: bind(link / "deps" / test.name, root)
                self.assertEqual(str(caught.exception), "signed cargo parent unavailable")

    def test_layout_receipt_is_closed_and_path_free(self):
        layout = dict(inheritedTarget="different", inheritedBuild="unset", targetEnv="matches", buildEnv="matches",
                                         reportedParent="expected-deps", physicalParent="target-debug-deps", physicalShape=["debug", "deps"], testName="hashed-test-name", cargoParent="same")
        row = receipt(layout, "win32-x64", "a" * 40, "123", "1", "b" * 64, "verified")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "receipt.json"
            write_receipt(path, row)
            self.assertNotIn(tmp, path.read_text())
            for altered in ({**row, "privatePath": tmp}, {**row, "qualified": 0}, {**row, "parentAndImageHeld": 1},
                            {**row, "postExecution": "passed"},
                            {**row, "layout": {**layout, "cargoParent": "different"}}):
                with self.assertRaises(ValueError): write_receipt(path, altered)

    def test_environment_relationship_is_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            expected = Path(tmp).resolve()
            self.assertEqual(relationship(None, expected), "unset")
            self.assertEqual(relationship(str(expected), expected), "matches")
            self.assertEqual(relationship(str(expected / "other"), expected), "different")
            self.assertEqual(relationship("relative", expected), "relative")
            self.assertEqual(reported_parent_class(expected / "debug/deps", expected, {}), "expected-deps")
            outside = expected / "inherited"
            self.assertEqual(reported_parent_class(outside / "debug/deps", expected,
                                                  {"CARGO_TARGET_DIR": str(outside)}), "separate-build-layout")
            self.assertEqual(reported_parent_class(outside, expected, {}), "other")
            self.assertEqual(component_shape(("private-client-name", "debug", "deps")), ["other", "debug", "deps"])
            self.assertEqual(component_shape(("debug", "build", "lasso-api", "abcd1234abcd1234", "out")),
                             ["debug", "build", "lasso-api", "hex", "out"])
            self.assertEqual(component_shape(("private",) * 9), ["overflow"])


if __name__ == "__main__": unittest.main()
