"""One acceptance invocation owns this cold catalog cache, never operator state."""
import hashlib
import os
from pathlib import Path
import shutil
import stat
import tempfile


class BrokerTrial:
    def __init__(self):
        self.root = Path(tempfile.mkdtemp(prefix="lasso-acceptance-")).resolve(strict=True)
        self.cache = self.root / "cache"
        self.cache.mkdir(mode=0o700)
        self.identities = self._identities()
        self.observations = []
        self.args = ("--suite-cache", str(self.root))

    def _identities(self):
        result = []
        for path in (self.root, self.cache):
            info = path.lstat()
            if (not stat.S_ISDIR(info.st_mode) or stat.S_IMODE(info.st_mode) != 0o700 or
                    info.st_uid != os.geteuid() or path.resolve(strict=True) != path):
                raise ValueError("invalid acceptance cache custody")
            result.append((info.st_dev, info.st_ino))
        return result

    def observe(self):
        if self._identities() != self.identities:
            raise ValueError("changed acceptance cache custody")
        receipts = list(self.cache.glob("*/receipt.json"))
        if len(receipts) != 1:
            raise ValueError("missing unique Broker receipt")
        path = receipts[0]
        if not stat.S_ISDIR(path.parent.lstat().st_mode):
            raise ValueError("redirected Broker payload")
        meta = path.lstat()
        if not stat.S_ISREG(meta.st_mode) or not 0 < meta.st_size <= 1048576 or meta.st_nlink != 1:
            raise ValueError("invalid Broker receipt")
        identity = (meta.st_dev, meta.st_ino, hashlib.sha256(path.read_bytes()).digest())
        if self.observations and identity != self.observations[0]:
            raise ValueError("Broker receipt replaced")
        self.observations.append(identity)

    def finish(self, results):
        if any(results.get(key, {}).get("ok") is not True for key in
               ("operator-profile", "broker-bootstrap", "browser", "operator-return")):
            raise ValueError("unconfirmed Broker trials")
        if self._identities() != self.identities or list(self.root.iterdir()) != [self.cache]:
            raise ValueError("unexpected retained Broker trial")
        if len(self.observations) != 4:
            raise ValueError("missing Broker consumer observations")
        self.observe()
        shutil.rmtree(self.cache)
        self.root.rmdir()
        return {"isolated": True, "sharedPayloads": 1}
