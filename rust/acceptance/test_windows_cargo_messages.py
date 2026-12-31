import json
from pathlib import Path
import tempfile
import unittest

from windows_cargo_messages import package, select


class CargoMessages(unittest.TestCase):
    def test_exact_package_and_artifact_selection(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "Cargo.toml"; manifest.touch()
            source = root / "windows_update.rs"; source.touch()
            package_id = "path+opaque#lasso-api@1"
            targets = [{"name": name, "kind": [kind], "src_path": str(source)} for name, kind in
                       (("windows_update", "test"), ("lasso-api", "bin"), ("lasso-gateway", "bin"))]
            metadata = json.dumps({"packages": [{"name": "lasso-api", "id": package_id,
                                                   "manifest_path": str(manifest), "targets": targets}]}).encode()
            package_value, target_sources = package(metadata, manifest, source)
            self.assertEqual(package_value, package_id)
            rows = []
            for name, kind in (("windows_update", "test"), ("lasso-api", "bin"), ("lasso-gateway", "bin")):
                rows.append({"reason": "compiler-artifact", "package_id": package_id,
                             "target": {"name": name, "kind": [kind], "src_path": str(source)},
                             "executable": str(root / (name + ".exe"))})
            data = lambda values: b"\n".join(json.dumps(v).encode() for v in values)
            self.assertEqual(set(select(data(rows), package_id, target_sources)),
                             {"windows_update", "lasso-api", "lasso-gateway"})
            for bad in (rows[:-1], rows + [rows[0]]):
                with self.assertRaises(ValueError):
                    select(data(bad), package_id, target_sources)
            rows[0]["target"]["src_path"] = str(manifest)
            with self.assertRaises(ValueError):
                select(data(rows), package_id, target_sources)


if __name__ == "__main__":
    unittest.main()
