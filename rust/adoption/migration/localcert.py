"""Isolated Linux certificate-store rehearsal. No system trust operations."""
import json
import atexit
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile

from cryptography import x509
from cryptography.hazmat.primitives import serialization as keys
from cryptography.hazmat.primitives.serialization import pkcs12

if not __debug__ or sys.platform != "linux" or len(sys.argv) != 2:
    raise SystemExit("requires Linux, assertions and a trusted binary directory")
os.umask(0o077)
bins = Path(sys.argv[1]).resolve(strict=True)
root = Path(tempfile.mkdtemp(prefix="lasso-migration-"))
stage = "acquisition"


def retained():
    print(json.dumps(dict(ok=False, failed=stage, retained=str(root))), file=sys.stderr)


atexit.register(retained)
(root / "REHEARSAL").write_text("generated-only-v1\n")
program = Path(subprocess.check_output(
    [bins / "examples/migration_store", root, "@localcert"],
    timeout=180, env={"PATH": ""}, text=True).strip())
names = {"rootCA.pem", "rootCA-key.pem", "mkcert.key", "mkcert.pem", "mkcert.pfx"}
legacy, backup, native, returned = (root / name for name in ("legacy", "backup", "native", "return"))


def issue(store):
    env = dict(PATH="", CAROOT=str(store), HOME=str(store), TMPDIR=str(root))
    for args in [["-pkcs12", "-p12-file", "mkcert.pfx"],
                 ["-key-file", "mkcert.key", "-cert-file", "mkcert.pem"]]:
        subprocess.run([program, *args, "-client", "*.typerefinery.localhost", "*.localhost"],
                       env=env, cwd=store, timeout=45, check=True, stdin=subprocess.DEVNULL,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def snapshot(store):
    info = store.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise ValueError("invalid directory")
    if {p.name for p in store.iterdir()} != names:
        raise ValueError("unexpected file set")
    files = {}
    for name in names:
        path = store / name
        info = path.lstat()
        if (not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_mode & 0o077
                or info.st_uid != os.geteuid() or not 0 < info.st_size <= 65536):
            raise ValueError("invalid material")
        files[name] = path.read_bytes()
    ca = x509.load_pem_x509_certificate(files["rootCA.pem"])
    leaf = x509.load_pem_x509_certificate(files["mkcert.pem"])
    # The provider uses the standard mkcert test-bundle password for its generated PFX.
    key, client, _ = pkcs12.load_key_and_certificates(files["mkcert.pfx"], b"changeit")
    if not ca.extensions.get_extension_for_class(x509.BasicConstraints).value.ca:
        raise ValueError("invalid authority")
    for cert, private in [(ca, keys.load_pem_private_key(files["rootCA-key.pem"], None)),
                          (leaf, keys.load_pem_private_key(files["mkcert.key"], None)),
                          (client, key)]:
        if cert is None or private is None or private.public_key() != cert.public_key():
            raise ValueError("mismatched key")
        cert.verify_directly_issued_by(ca)
    return files


def transfer(stage, denial=None):
    proc = subprocess.run([bins / "lasso-migration-rehearsal", root, stage],
                          timeout=12, umask=0o022, capture_output=True, env={"PATH": ""})
    if denial:
        assert proc.returncode == 1 and denial.encode() in proc.stderr, "unexpected refusal"
        assert not returned.exists()
    else:
        assert proc.returncode == 0 and json.loads(proc.stdout) == {"ok": True, "files": 5}


def refuse(fn):
    try:
        fn()
    except ValueError:
        return
    raise RuntimeError("invalid material accepted")


stage = "legacy-owner"
legacy.mkdir()
issue(legacy)
original = snapshot(legacy)
stage = "import"
transfer("localcert-import")
assert snapshot(backup) == snapshot(native) == original
leaf = native / "mkcert.key"
leaf.unlink()
transfer("localcert-return", "unexpected file set")
refuse(lambda: snapshot(native))
leaf.symlink_to(legacy / "mkcert.key")
transfer("localcert-return", "redirected member")
refuse(lambda: snapshot(native))
leaf.unlink()
leaf.write_bytes(original["rootCA-key.pem"])
refuse(lambda: snapshot(native))
leaf.write_bytes(b"invalid")
refuse(lambda: snapshot(native))
leaf.write_bytes(original["mkcert.key"])
leaf.chmod(0o644)
transfer("localcert-return", "invalid material")
refuse(lambda: snapshot(native))
leaf.chmod(0o600)
assert snapshot(native) == original
stage = "native-owner"
issue(native)
updated = snapshot(native)
assert all(updated[n] == original[n] for n in names if n.startswith("rootCA"))
assert all(updated[n] != original[n] for n in names if n.startswith("mkcert"))
authority = native / "rootCA.pem"
authority.write_bytes(original["mkcert.pem"])
transfer("localcert-return", "authority drift")
authority.write_bytes(original["rootCA.pem"])
assert snapshot(native) == updated
assert not returned.exists() and snapshot(legacy) == snapshot(backup) == original
stage = "rollback"
transfer("localcert-return")
assert snapshot(returned) == updated
stage = "previous-reader"
issue(returned)
final = snapshot(returned)
assert all(final[n] == original[n] for n in names if n.startswith("rootCA"))
assert snapshot(legacy) == snapshot(backup) == original
stage = "cleanup"
shutil.rmtree(root)
atexit.unregister(retained)
print(json.dumps(dict(ok=True, schema="localcert", files=5, preservedCA=True,
                      previousOwnerReadback=True, nativeRefusals=4, readerRefusals=5, qualified=False)))
