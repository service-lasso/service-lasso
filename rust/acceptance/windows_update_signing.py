"""Generate one development-only signed update fixture from explicit inputs."""
import hashlib
import json
import re


def signed(key, sequence, data, source_revision, host, issued):
    if (type(sequence) is not int or sequence < 1 or not isinstance(data, bytes) or not data
            or not isinstance(source_revision, str) or re.fullmatch(r"[0-9a-f]{40}", source_revision) is None
            or host not in ("windows-x86_64", "windows-aarch64") or type(issued) is not int or issued < 1):
        raise ValueError("update fixture identity")
    sha = hashlib.sha256(data).hexdigest()
    payload = json.dumps(dict(product="service-lasso-core-api", channel="stable", sequence=sequence,
        version=str(sequence), sourceCommit=source_revision, repository="service-lasso/service-lasso",
        host=host, stateSchema=1, protocol=1, issued=issued, expires=issued + 600, size=len(data),
        sha256=sha, url=f"https://github.com/service-lasso/service-lasso/releases/download/{sequence}/lasso-api-{host}.exe"))
    return sha, dict(key="fixture", payload=payload, signature=list(key.sign(payload.encode())))
