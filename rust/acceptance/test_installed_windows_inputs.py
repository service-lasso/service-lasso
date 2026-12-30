"""Synthetic source-level controls, never native or installed proof."""
from hashlib import sha256
import gzip
import io
import json
from pathlib import Path
import tarfile
import tempfile
import zipfile
import stat
import unittest

import installed_windows_inputs as target


def pe(machine):
    data = bytearray(256)
    data[:2] = b"MZ"
    data[60:64] = (64).to_bytes(4, "little")
    data[64:68] = b"PE\0\0"
    data[68:70] = machine.to_bytes(2, "little")
    data[84:86] = (112).to_bytes(2, "little")
    data[86:88] = (2).to_bytes(2, "little")
    data[88:90] = b"\x0b\x02"
    return bytes(data)


def archive(machine, changes=None):
    revision, version = "a" * 40, "0.1.0-dev.test"
    target_name = "win32-x64" if machine == 0x8664 else "win32-arm64"
    triple, host = target.TARGETS[target_name]
    members = {name + ".exe": pe(machine) for name in target.COMPONENTS | {"service-lasso"}}
    manifest = dict(schemaVersion=1, version=version, sourceRevision=revision, host=host,
                    components={name: target.digest(members[name + ".exe"]) for name in target.COMPONENTS})
    members["core-components.json"] = json.dumps(manifest).encode()
    provenance = dict(schemaVersion=1, classification="source-built-native-core-distribution",
                      productionAdmission=False, version=version, sourceRevision=revision, target=target_name,
                      host=host, triple=triple, componentManifestSha256=target.digest(members["core-components.json"]),
                      files={name: target.digest(value) for name, value in members.items()}, languageRuntimes=[])
    if changes:
        changes(members, provenance)
    members["core-provenance.json"] = json.dumps(provenance).encode()
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.USTAR_FORMAT) as tar:
        for name, value in sorted(members.items()):
            entry = tarfile.TarInfo(name)
            entry.size, entry.mode = len(value), 0o644 if name.endswith(".json") else 0o755
            tar.addfile(entry, io.BytesIO(value))
    return gzip.compress(buffer.getvalue()), revision, version, target_name


def client_archive(machine, role, bad=False):
    target_name = "win32-x64" if machine == 0x8664 else "win32-arm64"
    revision = "b" * 40
    version = ("0.1.0-dev." + revision[:12]) if role == "tui" else "0.1.0-dev.bbbbbbb"
    name = "service-lasso-tui.exe" if role == "tui" else "service-lassoctl.exe"
    binary = pe(machine)
    members = [(name, binary)]
    if role == "cli":
        provenance = dict(schemaVersion=2, command="service-lassoctl", version=version,
                          source=dict(repository="service-lasso/service-lasso-cli", commit=revision),
                          implementation="rust", languageRuntimes=[], executable=dict(name=name,
                          sha256=target.digest(binary), platform="win32", architecture=target_name.split("-")[1]),
                          build=dict(target=target.TARGETS[target_name][0], rustc="rustc test", cargoLockSHA256="c" * 64))
        if bad:
            provenance["implementation"] = "other"
        members.append(("provenance.json", json.dumps(provenance).encode()))
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as bundle:
        for filename, data in members:
            entry = zipfile.ZipInfo(filename, (1980, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = (stat.S_IFREG | (0o644 if filename.endswith(".json") else 0o755)) << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            bundle.writestr(entry, data)
    return stream.getvalue(), revision, version, target_name, binary


class Inputs(unittest.TestCase):
    def check(self, raw, revision, version, host):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "core.tar.gz"
            path.write_bytes(raw)
            return target.core(dict(path=str(path), sha256=sha256(raw).hexdigest(), version=version, revision=revision), host)

    def test_both_pe_architectures(self):
        for machine in (0x8664, 0xAA64):
            self.assertIn("lasso-api.exe", self.check(*archive(machine)))

    def test_wrong_target_and_resealed_wrong_image_fail(self):
        raw, revision, version, _ = archive(0x8664)
        with self.assertRaises(ValueError):
            self.check(raw, revision, version, "win32-arm64")
        def replace(members, provenance):
            members["service-lasso.exe"] = pe(0xAA64)
            provenance["files"]["service-lasso.exe"] = target.digest(members["service-lasso.exe"])
        with self.assertRaises(ValueError):
            self.check(*archive(0x8664, replace))

    def test_extra_or_wrong_typed_provenance_fails(self):
        for mutation in (lambda m, p: p.update(extra=True),
                         lambda m, p: p.update(productionAdmission=0),
                         lambda m, p: m.pop("lasso-api.exe")):
            with self.assertRaises(ValueError):
                self.check(*archive(0x8664, mutation))

    def test_client_archives_and_negative_identity(self):
        for machine in (0x8664, 0xAA64):
            for role in ("cli", "tui"):
                raw, revision, version, host, binary = client_archive(machine, role)
                with tempfile.TemporaryDirectory() as tmp:
                    path = Path(tmp) / "client.zip"
                    path.write_bytes(raw)
                    pin = dict(path=str(path), sha256=target.digest(raw), revision=revision, version=version)
                    if role == "tui":
                        pin["binarySha256"] = target.digest(binary)
                    self.assertEqual(target.client(pin, host, role), target.digest(binary))
                    with self.assertRaises(ValueError):
                        target.client(pin, "win32-arm64" if host == "win32-x64" else "win32-x64", role)
                    path.write_bytes(raw + b"altered")
                    with self.assertRaises(ValueError):
                        target.client(pin, host, role)
        raw, revision, version, host, _ = client_archive(0x8664, "cli", bad=True)
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "client.zip"
            path.write_bytes(raw)
            with self.assertRaises(ValueError):
                target.client(dict(path=str(path), sha256=target.digest(raw), revision=revision, version=version), host, "cli")


if __name__ == "__main__":
    unittest.main()
