"""Exercise actual large policy frames and the legacy worker ceiling on Linux."""
import json
import os
from pathlib import Path
import secrets
import select
import subprocess
import sys
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def check(condition):
    if not condition:
        raise AssertionError("large catalog check failed")


def run(bins, base, catalog, extended):
    workspace = base / ("extended" if extended else "legacy")
    workspace.mkdir(mode=0o700)
    admin = secrets.token_hex(32)
    worker = bins / ("lasso-api" if extended else "examples/faults")
    proc = subprocess.Popen(
        [bins / "lasso-gateway", workspace, catalog, bins / "lasso-process-custodian", worker],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env=dict(PATH="", SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=secrets.token_hex(32)))
    try:
        check(select.select([proc.stdout], [], [], 20)[0])
        ready = json.loads(proc.stdout.readline())

        def get(path):
            req = Request(ready["api"] + path, headers={"Authorization": "Bearer " + admin})
            with urlopen(req, timeout=10) as result:
                return json.load(result)

        check(get("/api/health")["status"] == "ok")
        try:
            rows = get("/api/services")["services"]
            check(extended and len(rows) == 1000)
            check(all(row["description"] == "d" * 1200 for row in rows))
        except HTTPError as error:
            check(not extended and error.code == 413)
        check(get("/api/health")["status"] == "ok")
        check(Path(f"/proc/{ready['pid']}/exe").resolve() == worker)
    finally:
        proc.stdin.close()
        check(proc.wait(timeout=10) == 0)


if __name__ == "__main__":
    bins = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        catalog = base / "catalog"
        catalog.mkdir()
        for index in range(1000):
            name = f"demo{index:04}"
            folder = catalog / name
            folder.mkdir()
            (folder / "service.json").write_text(json.dumps(dict(
                id=name, name=name, description="d" * 1200,
                executable=str(bins / "lasso-process-fixture"), args=["sleep"])))
        for extended in (False, True):
            run(bins, base, catalog, extended)
        print("PASS large listing, bounded legacy refusal and health without worker replacement")
