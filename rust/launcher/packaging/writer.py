"""Generated-only configuration writer qualification for verified Core archives."""
import argparse
from contextlib import contextmanager
import http.client
import json
from pathlib import Path
import platform
import os
import select
import secrets
import stat
import shutil
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit

from qualify import decode, digest, verify


@contextmanager
def listener(command, env):
    child = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.DEVNULL, text=True)
    try:
        data = bytearray()
        deadline = time.monotonic() + 20
        while len(data) < 65536:
            wait = deadline - time.monotonic()
            if wait <= 0 or not select.select([child.stdout], [], [], wait)[0]:
                raise TimeoutError("canonical launch did not settle")
            block = os.read(child.stdout.fileno(), 65536 - len(data))
            if not block:
                raise RuntimeError("canonical launch exited before readiness")
            data.extend(block)
            try:
                event = json.loads(data)
            except (json.JSONDecodeError, UnicodeDecodeError):
                continue
            assert event["ok"] and event["apiReachable"] and event["outcome"] == "started"
            url = urlsplit(event["apiUrl"])
            assert url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
            yield url.port
            break
        else:
            raise RuntimeError("oversized canonical readiness")
    finally:
        child.stdin.close()
        try:
            status = child.wait(timeout=20)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=10)
            raise
        finally:
            child.stdout.close()
    assert status == 0, "canonical shutdown failed"


def call(port, token, code=200, body=None, key=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
    if key:
        headers["Idempotency-Key"] = key
    try:
        conn.request("GET" if body is None else "PUT", "/api/services/demo/config",
                     None if body is None else json.dumps(body), headers)
        response = conn.getresponse()
        raw = response.read(262145)
        assert len(raw) <= 262144 and token.encode() not in raw
        assert response.status == code, (key, response.status, code)
        return json.loads(raw)
    finally:
        conn.close()


def tree(member):
    info = member.lstat()
    identity = (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
                info.st_nlink, info.st_mtime_ns, info.st_ctime_ns)
    if stat.S_ISDIR(info.st_mode):
        return identity, {child.name: tree(child) for child in member.iterdir()}
    if stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
        return identity, digest(member.read_bytes())
    raise ValueError("redirected or unexpected trial entry")


def inspect(gateway, work, catalog):
    before = (tree(work), tree(catalog))
    raw = (work / ".service-lasso/native-state/state.json").read_bytes()
    generation = decode(raw)["generation"]
    assert type(generation) is int and generation > 0
    result = subprocess.run([gateway, "--inspect-journals", work], env={"PATH": ""},
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=20)
    if before != (tree(work), tree(catalog)):
        raise ValueError("inspection changed generated workspace")
    if result.returncode != 0 or result.stderr or len(result.stdout) > 1024:
        raise ValueError("stopped journal reader unavailable")
    evidence = decode(result.stdout)
    if (not isinstance(evidence, dict) or type(evidence.get("generation")) is not int
            or evidence.get("selectionAuthorized") is not False
            or evidence != dict(generation=generation, scope="operator-workflow-command-v2",
                                selectionAuthorized=False)):
        raise ValueError("unproven journal profile")
    return generation


def exercise(root, held, writer_only):
    installed, source, work, catalog = [root / p for p in ("bin", "source", "work", "catalog")]
    installed.mkdir(mode=0o700)
    for name, (data, mode) in held.items():
        path = installed / name
        path.write_bytes(data)
        path.chmod(mode)
    gateway = installed / "lasso-gateway"
    (root / "staging").mkdir(mode=0o700)
    owner = secrets.token_hex(32)
    env = dict(HOME=str(root), PATH="", TMPDIR=str(root / "staging"), SERVICE_LASSO_API_TOKEN=owner,
               LASSO_OBSERVER_TOKEN=secrets.token_hex(32), SERVICE_LASSO_PORT="0",
               LASSO_WRITABLE_CATALOG="1")
    work.mkdir(mode=0o700)
    (source / "demo").mkdir(parents=True, mode=0o700)
    manifest = dict(id="demo", name="Before", description="Generated writer qualification",
                    executable=str(gateway), args=["--version"])
    original = json.dumps(manifest, indent=2).encode()
    path = "demo/service.json"
    (source / path).write_bytes(original)
    result = subprocess.run([gateway, "--prepare-editor", source, catalog, work],
                            stdin=subprocess.DEVNULL, capture_output=True, env=env, timeout=20)
    assert result.returncode == 0 and json.loads(result.stdout) == {"prepared": True}
    cmd = [installed / "service-lasso", "start", "--workspace-root", work,
           "--services-root", catalog, "--json"]
    content = json.dumps(dict(manifest, name="Accepted"), indent=2)
    with listener(cmd, env) as port:
        prior = call(port, owner)
        assert prior["hash"] == digest(original)
        request = dict(expectedRevision=prior["revision"], expectedHash=prior["hash"], content=content)
        receipt = call(port, owner, 200, request, "first")
        accepted = (catalog / path).read_bytes()
        assert accepted != original and digest(accepted) == receipt["hash"]
        assert json.loads(accepted) == dict(manifest, name="Accepted")
    generations = []
    if not writer_only:
        generations.append(inspect(gateway, work, catalog))
    with listener(cmd, env) as port:
        assert call(port, owner, 200, request, "first") == receipt
        current = call(port, owner)
        assert current["hash"] == digest(accepted) and current["revision"] != prior["revision"]
        assert current["backupCount"] == 1
        new = dict(content=json.dumps(dict(manifest, name="Returned")),
                   expectedRevision=current["revision"], expectedHash=current["hash"])
        for label, body, status in [
            ("old-hash", dict(new, expectedHash=prior["hash"]), 409),
            ("old-revision", dict(new, expectedRevision=prior["revision"]), 409),
            ("without-hash", {k:v for k,v in new.items() if k != "expectedHash"}, 428),
            ("without-revision", {k:v for k,v in new.items() if k != "expectedRevision"}, 409),
            ("unconditional", dict(content=new["content"]), 409),
        ]:
            call(port, owner, status, body, label)
            assert (catalog / path).read_bytes() == accepted
            assert call(port, owner) == current
        saved = call(port, owner, 200, new, "current")
        returned = (catalog / path).read_bytes()
        assert json.loads(returned) == dict(manifest, name="Returned")
        assert saved["hash"] == digest(returned)
    if not writer_only:
        generations.append(inspect(gateway, work, catalog))
        assert generations[-1] > generations[0]
    with listener(cmd, env) as port:
        final = call(port, owner)
        assert final["hash"] == digest(returned) and final["backupCount"] == 2
    assert (source / path).read_bytes() == original
    for name, (data, _) in held.items():
        assert (installed / name).read_bytes() == data
    return generations


def main():
    if not __debug__ or sys.platform != "linux" or platform.machine() != "x86_64":
        raise SystemExit("requires assertions and Linux x86-64")
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory",type=Path,required=True)
    for name in ("version", "source-revision", "archive-sha256"):
        parser.add_argument("--"+name, required=True)
    parser.add_argument("--writer-only", action="store_true",
                        help="W1 diagnostic only, without any claim about journal compatibility")
    args = parser.parse_args()
    held = verify(args.directory,args.version,args.source_revision,"linux-x64",args.archive_sha256)
    # The distribution owner requires a non-writable ancestor chain.
    root = Path(tempfile.mkdtemp(dir=Path.home(), prefix="return-writer-")).resolve()
    try:
        generations = exercise(root, held, args.writer_only)
    except BaseException:
        print("Preserved private returning writer trial", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    print(json.dumps(dict(suite="native-writer", host="linux-x64", sourceRevision=args.source_revision,
        archiveSha256=args.archive_sha256, version=args.version, binaries={k:digest(v[0])
        for k,v in held.items() if not k.endswith(".json")}, staleHashRejected=True,
        staleRevisionRejected=True, unconditionalRefused=True, durableReadback=True,
        replay=True, journalGenerations=generations, journalReadback=not args.writer_only,
        selectionAuthorized=False, liveAdoption=False)))


if __name__ == "__main__":
    main()
