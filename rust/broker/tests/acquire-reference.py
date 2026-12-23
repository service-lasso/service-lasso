"""Acquire the exact immutable test peer; extract only its pinned regular binary."""
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import stat
import sys
import tarfile
import time
import urllib.parse
import urllib.request
import zipfile

RELEASE = "2026.10.15-3590178"
HOSTS = {
    "Linux": ("secretsbroker-linux.tar.gz", "secretsbroker", "5827a621bca6173d2d578e1acf9a4f074fc836bc5c89e73a15aedbf259124614"),
    "Windows": ("secretsbroker-win32.zip", "secretsbroker.exe", "0be11e53feb902871c407bd4bed7f557ec5aa11b52e769e703f9f7555350c852"),
}
MAXIMUM = 64 * 1024 * 1024


class SecureRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, fp, code, message, headers, url):
        parsed = urllib.parse.urlparse(url)
        if parsed.scheme != "https" or parsed.username or parsed.password:
            raise RuntimeError("unsafe test-peer redirect")
        return super().redirect_request(request, fp, code, message, headers, url)


def main():
    root = Path(sys.argv[1])
    if not root.is_absolute() or not root.is_dir() or root.is_symlink():
        raise RuntimeError("owned absolute test-peer directory required")
    if platform.machine().lower() not in ("x86_64", "amd64"):
        raise RuntimeError("no declared test-peer artifact for this architecture")
    asset, name, expected = HOSTS[platform.system()]
    url = f"https://github.com/service-lasso/lasso-secretsbroker/releases/download/{RELEASE}/{asset}"
    opener = urllib.request.build_opener(SecureRedirect)
    deadline = time.monotonic() + 90
    data = bytearray()
    with opener.open(url, timeout=20) as response:
        while chunk := response.read1(65536):
            data.extend(chunk)
            if len(data) > MAXIMUM or time.monotonic() > deadline:
                raise RuntimeError("test-peer download bound")
    if hashlib.sha256(data).hexdigest() != expected:
        raise RuntimeError("test-peer archive checksum mismatch")
    if asset.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            members = [m for m in archive.infolist() if m.filename == name and not m.is_dir()]
            if len(members) != 1 or members[0].file_size > MAXIMUM or stat.S_IFMT(members[0].external_attr >> 16) not in (0, stat.S_IFREG):
                raise RuntimeError("test-peer binary inventory mismatch")
            binary = archive.read(members[0])
    else:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
            members = [m for m in archive.getmembers() if m.name in (name, "./" + name) and m.isfile()]
            if len(members) != 1 or members[0].size > MAXIMUM:
                raise RuntimeError("test-peer binary inventory mismatch")
            binary = archive.extractfile(members[0]).read(MAXIMUM + 1)
    if not binary or len(binary) > MAXIMUM:
        raise RuntimeError("test-peer binary size")
    target = root / name
    descriptor = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o700)
    with os.fdopen(descriptor, "wb") as stream:
        stream.write(binary)
    print(json.dumps({"binary": str(target), "release": RELEASE, "archiveSha256": expected}))


if __name__ == "__main__":
    main()
