"""Generated Linux stores only. No host trust installation."""
import json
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


def require(value):
    if not value:
        raise ValueError("invalid localcert trial")


def verify(data):
    names = {"rootCA.pem", "rootCA-key.pem", "mkcert.pfx", "mkcert.key", "mkcert.pem"}
    require({p.name for p in data.iterdir()} == names)
    files = {}
    for name in names:
        p = data / name
        m = p.lstat()
        require(stat.S_ISREG(m.st_mode) and m.st_uid == os.geteuid() and m.st_nlink == 1
                and not m.st_mode & 0o077 and 0 < m.st_size <= 65536)
        files[name] = p.read_bytes()
    ca = x509.load_pem_x509_certificate(files["rootCA.pem"])
    leaf = x509.load_pem_x509_certificate(files["mkcert.pem"])
    key, client, _ = pkcs12.load_key_and_certificates(files["mkcert.pfx"], b"changeit")
    require(ca.extensions.get_extension_for_class(x509.BasicConstraints).value.ca)
    for cert, private in [(ca, keys.load_pem_private_key(files["rootCA-key.pem"], None)),
                          (leaf, keys.load_pem_private_key(files["mkcert.key"], None)), (client, key)]:
        require(cert is not None and private is not None and private.public_key() == cert.public_key())
        cert.verify_directly_issued_by(ca)
    for cert in (leaf, client):
        sans = cert.extensions.get_extension_for_class(x509.SubjectAlternativeName).value
        require(set(sans.get_values_for_type(x509.DNSName)) == {"*.typerefinery.localhost", "*.localhost"})


def trial(program, mask):
    root = Path(tempfile.mkdtemp(prefix="private-cert-proof-")).resolve()
    try:
        result = subprocess.run([program], cwd=root, env={"PATH": "", "TMPDIR": str(root)},
                                timeout=400, capture_output=True, text=True, umask=mask, check=True)
        data = Path(result.stdout.strip())
        require(data.name == "data" and data.resolve() == data and data.parent.parent == root)
        require(all(not p.stat().st_mode & 0o077 for p in (data, data.parent)))
        verify(data)
    except BaseException:
        print("Retained private trial:", root, file=sys.stderr)
        raise
    shutil.rmtree(root)


if __name__ == "__main__":
    require(len(sys.argv) == 2 and sys.platform == "linux")
    for mask in (0o022, 0o077):
        trial(Path(sys.argv[1]).resolve(strict=True), mask)
    print(json.dumps(dict(qualified=False, generatedStores=2, filesPerStore=5, repeatEffects=0)))
