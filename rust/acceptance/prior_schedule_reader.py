"""Build the pinned pre-cooperative develop reader in an isolated target."""
import hashlib
from pathlib import Path
import os
import subprocess
import sys
import tarfile

REVISION = "5668cd225725cb884e755beb0d41793b3624970b"


def build(root, directory):
    """The caller owns a fresh temporary directory. No mutable historical checkout."""
    path = Path(directory).resolve()
    archive = path / "reader.tar"
    exists = subprocess.run(["git", "cat-file", "-e", REVISION + "^{commit}"],
                            cwd=root, stderr=subprocess.DEVNULL, timeout=30)
    if exists.returncode:
        # A shallow checkout may lack this exact develop ancestor. Fetch
        # into the temporary store, never modifying the working checkout.
        root = path / "source"
        subprocess.run(["git", "init", "--bare", str(root)], check=True,
                       stdout=sys.stderr, timeout=30)
        subprocess.run(["git", "fetch", "--depth=1", "--no-tags",
                        "https://github.com/service-lasso/service-lasso.git", REVISION],
                       cwd=root, env=dict(os.environ,GIT_TERMINAL_PROMPT="0"),
                       check=True, stdout=sys.stderr, timeout=180)
    with archive.open("xb") as output:
        subprocess.run(["git", "archive", "--format=tar", REVISION, "rust"], cwd=root,
                       stdout=output, check=True, timeout=90)
    with tarfile.open(archive) as source:
        for member in source:
            if (not (member.isfile() or member.isdir())
                    or Path(member.name).parts[:1] != ("rust",)
                    or ".." in Path(member.name).parts):
                raise ValueError("unexpected prior source entry")
            source.extract(member, path, filter="data")
    target = path / "target"
    for crate in ("process", "api"):
        subprocess.run(["cargo","build","--locked","--manifest-path",f"rust/{crate}/Cargo.toml","--bins"],
                       cwd=path, env=dict(os.environ,CARGO_TARGET_DIR=str(target)),
                       check=True, timeout=900,stdout=sys.stderr)
    return target / "debug"


def identities(binary):
    suffix = ".exe" if os.name == "nt" else ""
    return {name: hashlib.sha256((Path(binary) / (name+suffix)).read_bytes()).hexdigest()
            for name in ("lasso-gateway","lasso-api","lasso-process-custodian")}

