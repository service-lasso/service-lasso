"""Generated archive controls plus identity refusal on the actual trusted TUI."""
import gzip
import io
from pathlib import Path
import sys
import tarfile
import tempfile

from installed_rust import LIMIT, decode, digest, read, require
from installed_suite import NAME, extract, stage


def check(pins):
    pin = pins["tui"]
    data = extract(pin)
    refused = 0
    def reject(altered, reason):
        nonlocal refused
        try:
            extract(altered)
        except ValueError as exc:
            require(str(exc) == reason, f"wrong refusal: {exc}")
            refused += 1
            return
        raise ValueError("bad archive accepted")

    reject(dict(pin, sha256="0" * 64), "archive pin")
    reject(dict(pin, binarySha256="0" * 64), "TUI payload")
    reject(dict(pin, version="0.1.0-dev.000000000000"), "TUI version")
    reject(dict(pin, extra=True), "TUI fields")
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        for names in [(NAME, NAME), (NAME, NAME + "-rs"), ("../" + NAME,), (NAME + "-rs",)]:
            raw = io.BytesIO()
            with tarfile.open(fileobj=raw, mode="w", format=tarfile.USTAR_FORMAT) as output:
                for name in names:
                    member = tarfile.TarInfo(name)
                    member.size, member.mode = 64, 0o755
                    output.addfile(member, io.BytesIO(data[:64]))
            blob = gzip.compress(raw.getvalue())
            path = root / "bad.tar.gz"
            path.write_bytes(blob)
            reject(dict(pin, path=str(path), sha256=digest(blob), binarySha256=digest(data[:64])), "inventory")
        # Use only the independently pinned real executable for process checks.
        revision = pin["revision"]
        other = revision[:-1] + ("1" if revision[-1] != "1" else "2")
        try:
            stage(dict(pin, revision=other), root)
        except ValueError as exc:
            require(str(exc) == "TUI identity", "wrong refusal")
            refused += 1
    require(refused == 9, "missing refusal")
    return refused


if __name__ == "__main__":
    check(decode(read(Path(sys.argv[1]), 65536)))
    print("PASS: 9 archive, metadata and installed process refusals")
