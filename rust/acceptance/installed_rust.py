"""Source-archive rehearsal. Never promotes or qualifies a release."""
import argparse
import gzip
import hashlib
import http.client
import io
import json
import os
from pathlib import Path
import platform
import re
import secrets
import selectors
import signal
import shutil
import subprocess
import tarfile
import sys
import tempfile
import time
from urllib.parse import urlsplit

LIMIT = 256 * 1024 * 1024
COMPONENTS = {"lasso-api", "lasso-gateway", "lasso-process-custodian"}
CORE = COMPONENTS | {"service-lasso", "core-provenance.json", "core-components.json"}
CLI = {"service-lassoctl", "provenance.json"}


def require(ok, why):
    if not ok:
        raise ValueError(why)


def decode(raw):
    def unique(items):
        obj = dict(items)
        require(len(obj) == len(items), "duplicate")
        return obj

    def invalid(_):
        raise ValueError("invalid constant")

    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid)


def same(left, right):
    # Python equality would otherwise equate True and 1 in version fields.
    return json.dumps(left, sort_keys=True) == json.dumps(right, sort_keys=True)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read(path, limit):
    require(path.is_file() and not path.is_symlink(), "input type")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(0 < len(data) <= limit, "input size")
    return data


def unpack(pin, names):
    require(pin.keys() == {"path", "sha256", "version", "revision"}, "pin fields")
    require(re.fullmatch("[0-9a-f]{40}", pin["revision"]) and
            re.fullmatch("[0-9A-Za-z.+-]{1,100}", pin["version"]), "pin identity")
    raw = read(Path(pin["path"]), LIMIT)
    require(digest(raw) == pin["sha256"], "archive pin")
    with gzip.GzipFile(fileobj=io.BytesIO(raw)) as gz:
        payload = gz.read(LIMIT + 1)
    require(len(payload) <= LIMIT and len(payload) % 512 == 0, "payload size")
    files = {}
    with tarfile.open(fileobj=io.BytesIO(payload), mode="r:") as archive:
        for member in archive:
            name = member.name
            require(name in names and name not in files and member.isreg() and
                    not member.pax_headers and not member.issparse() and
                    member.mode == (0o644 if name.endswith(".json") else 0o755),
                    "inventory")
            data = archive.extractfile(member).read()
            if not name.endswith(".json"):
                require(data[:6] == b"\x7fELF\x02\x01" and data[18:20] == b"\x3e\0"
                        and int.from_bytes(data[16:18], "little") in (2, 3), "native image")
            files[name] = data
        require(len(payload) >= archive.offset + 1024 and not any(payload[archive.offset:]),
                "archive tail")
    require(files.keys() == names, "incomplete inventory")
    return files


def verify(pair):
    require(pair.keys() == {"core", "cli"}, "roles")
    core, cli = pair["core"], pair["cli"]
    files = unpack(core, CORE)
    manifest = decode(files["core-components.json"])
    require(same(manifest, dict(schemaVersion=1, version=core["version"],
                             sourceRevision=core["revision"], host="linux-x86_64",
                             components={name: digest(files[name]) for name in COMPONENTS})),
            "component identity")
    hashes = {n: digest(b) for n, b in files.items() if n != "core-provenance.json"}
    require(same(decode(files["core-provenance.json"]), dict(
        schemaVersion=1, classification="source-built-native-core-distribution",
        productionAdmission=False, version=core["version"], sourceRevision=core["revision"],
        target="linux-x64", host="linux-x86_64", triple="x86_64-unknown-linux-gnu",
        componentManifestSha256=hashes["core-components.json"], files=hashes,
        languageRuntimes=[])), "core provenance")
    operator = unpack(cli, CLI)
    provenance = decode(operator["provenance.json"])
    build = provenance.pop("build")
    require(build.keys() == {"target", "rustc", "cargoLockSHA256"} and
            build["target"] == "x86_64-unknown-linux-gnu" and build["rustc"].startswith("rustc ")
            and re.fullmatch("[0-9a-f]{64}", build["cargoLockSHA256"]), "cli build")
    require(same(provenance, dict(
        schemaVersion=2, command="service-lassoctl", version=cli["version"],
        source={"repository": "service-lasso/service-lasso-cli", "commit": cli["revision"]},
        implementation="rust", languageRuntimes=[], executable=dict(
            name="service-lassoctl", sha256=digest(operator["service-lassoctl"]),
            platform="linux", architecture="x64"))), "cli provenance")
    return files | operator


def event(proc):
    with selectors.DefaultSelector() as selector:
        selector.register(proc.stdout, selectors.EVENT_READ)
        until = time.monotonic() + 25
        raw = bytearray()
        while b"\n" not in raw:
            remaining = until - time.monotonic()
            require(remaining > 0 and selector.select(remaining), "readiness timeout")
            block = os.read(proc.stdout.fileno(), 8193 - len(raw))
            require(block and len(raw) + len(block) <= 8192, "readiness frame")
            raw.extend(block)
    return decode(raw.split(b"\n")[0])


def ready(proc):
    info = event(proc)
    url = urlsplit(info["api"])
    require(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port and
            url.netloc == f"127.0.0.1:{url.port}" and not (url.path or url.query or url.fragment),
            "local listener")
    return info["api"], url.port, info


def run_cli(args, home, env, routes, *, timeout=20):
    # A new session confines even a child which inherits the capture pipes.
    # Keep the group leader unreaped until cleanup so its group identity cannot
    # be recycled; the pidfd supplies an authoritative exit observation.
    client = subprocess.Popen(args, cwd=home, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              env=env, start_new_session=True)
    handle = None
    try:
        handle = os.pidfd_open(client.pid)
        if routes is not None:
            from installed_recovery import children
            deadline = time.monotonic() + min(timeout, 10)
            with selectors.DefaultSelector() as selector:
                selector.register(handle, selectors.EVENT_READ)
                while time.monotonic() < deadline:
                    require(not selector.select(0), "CLI exited before identity")
                    owned = children(client.pid)
                    if owned:
                        require(len(owned) == 1, "CLI child count")
                        child = owned.pop()
                        try:
                            if (os.path.samefile(f"/proc/{client.pid}/exe", routes["launcher"])
                                    and os.path.samefile(f"/proc/{child}/exe", routes["cli_image"])
                                    and children(client.pid) == {child}):
                                break
                        except FileNotFoundError:
                            pass
                else:
                    raise ValueError("CLI identity timeout")
        stdout, stderr = client.communicate(timeout=timeout)
        return subprocess.CompletedProcess(args, client.returncode, stdout, stderr)
    except BaseException:
        handles = []
        uncertain = False
        # waitid with WNOWAIT checks ownership without reaping. In particular,
        # communicate may have reaped during interruption; never signal a group
        # after losing the leader that reserved its identity.
        try:
            os.waitid(os.P_PID, client.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
            owned = True
        except ChildProcessError:
            owned = False
            uncertain = True
        if owned:
            try:
                for entry in Path('/proc').iterdir():
                    if not entry.name.isdecimal():
                        continue
                    try:
                        pid = int(entry.name)
                        if os.getpgid(pid) == client.pid and pid != client.pid:
                            handles.append(os.pidfd_open(pid))
                    except ProcessLookupError:
                        continue
            except OSError:
                uncertain = True
            # Signal even if inventory failed; the unreaped leader pins the ID.
            try:
                os.killpg(client.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            except OSError:
                uncertain = True
        try:
            client.communicate(timeout=5)
            with selectors.DefaultSelector() as selector:
                for child_handle in handles:
                    selector.register(child_handle, selectors.EVENT_READ)
                deadline = time.monotonic() + 5
                while selector.get_map():
                    remaining = deadline - time.monotonic()
                    require(remaining > 0, "CLI descendants still live")
                    for key, _ in selector.select(remaining):
                        selector.unregister(key.fd)
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("CLI teardown unconfirmed") from exc
        finally:
            for child_handle in handles:
                os.close(child_handle)
        if uncertain:
            raise RuntimeError("CLI teardown unconfirmed")
        raise
    finally:
        if handle is not None:
            os.close(handle)


def exercise(home, installed, pair, env, credentials, prior_replies, hashes, custody, routes=None):
    admin, observer, mcp = credentials
    owner = subprocess.Popen(
        [installed / "service-lasso", "serve", "--noautostart", "--services-root",
         home / "services", "--workspace-root", home / "workspace"], cwd=home,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=dict(env, SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=observer,
                 LASSO_MCP_READ_TOKEN=mcp))
    try:
        api, port, first = ready(owner)

        def request(path, token, body=None, expected=200, key=None):
            client = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
            try:
                headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
                if key:
                    headers["Idempotency-Key"] = key
                client.request("POST" if body else "GET", path,
                               json.dumps(body) if body else None, headers)
                response = client.getresponse()
                raw = response.read(1048577)
                require(response.status == expected and len(raw) <= 1048576,
                        f"HTTP {path} status {response.status}")
                require(all(s.encode() not in raw for s in (admin, observer, mcp)), "redaction")
                return decode(raw)
            finally:
                client.close()

        def rpc(method, params):
            response = request("/api/mcp", mcp, dict(jsonrpc="2.0", id=1,
                                                      method=method, params=params))
            require(response["id"] == 1 and response["jsonrpc"] == "2.0", "MCP envelope")
            return response["result"]

        def check(running):
            summary = request("/api/dashboard", admin)["summary"]
            require(same(summary["servicesRunning"], int(running)), "dashboard")
            result = rpc("tools/call", dict(name="service_lasso_list_services", arguments={}))
            rows = result["structuredContent"]["services"]
            require(len(rows) == 1 and rows[0]["id"] == "demo" and
                    rows[0]["lifecycle"]["running"] is running, "MCP service")
            command = [installed / "service-lassoctl"] if routes is None else [installed / "service-lasso", "cli"]
            client_env = env if routes is None else routes["env"]
            args = [*command, "--core-url", api, "service", "list", "--json"]
            def invoke(token):
                return run_cli(args, home, dict(client_env, SERVICE_LASSO_CORE_TOKEN=token), routes)

            output = invoke(admin)
            require(output.returncode == 0 and b'"demo"' in output.stdout, "CLI read")
            require(admin.encode() not in output.stdout + output.stderr, "CLI redaction")
            decode(output.stdout)
            invalid = secrets.token_hex(32)
            refusal = invoke(invalid)
            require(refusal.returncode == 1 and not refusal.stdout and
                    invalid.encode() not in refusal.stderr, "CLI refusal")

        init = rpc("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                  "clientInfo": {"name": "installed-proof", "version": "1"}})
        require(init["protocolVersion"] == "2025-11-25", "MCP initialize")
        denied = rpc("tools/call", dict(name="service_lasso_start_service",
                                        arguments={"serviceId": "demo"}))
        require(denied.get("isError") is True, "MCP refusal")
        request("/api/services/demo/start", observer, {"confirm": True}, 403)
        check(False)
        # Replaying a recorded start across an upgrade must never restart a stopped service.
        start = "/api/services/demo/start"
        for key, receipt in prior_replies.items():
            replay = request(start, admin, {"confirm": True}, key=key)
            require(same(replay, receipt), "cross-version replay")
            check(False)
        key = secrets.token_hex(16)
        receipt = request(start, admin, {"confirm": True}, key=key)
        require(type(receipt["state"]["pid"]) is int, "real process")
        prior_replies[key] = receipt
        check(True)

        def continuity():
            check(True)
            require(same(request(start, admin, {"confirm": True}, key=key), receipt),
                    "worker restart replay")
            current = request("/api/services", admin)["services"][0]
            require(current["lifecycle"]["pid"] == receipt["state"]["pid"], "service replaced")

        from installed_recovery import recover
        recover(home, env if routes is None else routes["env"], api, observer, owner, first, event, hashes, continuity,
                custody, receipt["state"]["pid"], routes=routes)
        request("/api/services/demo/stop", admin, {"confirm": True})
        check(False)
    finally:
        owner.stdin.close()
        try:
            code = owner.wait(timeout=25)
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=10)
            raise
        finally:
            owner.stdout.close()
        if sys.exc_info()[0] is None:
            require(code == 0, "shutdown")
    require(not any((home / "tmp").iterdir()), "staging leak")
    return {k: {f: pin[f] for f in ("sha256", "version", "revision")} for k, pin in pair.items()}


def rehearse(candidates, fixture, tui, tui_hash, *, catalog_tui=None):
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "host")
    require(candidates.keys() == {"prior", "current"}, "release set")
    for role in ("core", "cli"):
        for key in ("version", "revision", "sha256"):
            require(candidates["prior"][role][key] != candidates["current"][role][key],
                    "distinct candidates")
    verified = {name: verify(pair) for name, pair in candidates.items()}
    terminal = read(tui, LIMIT)
    require(digest(terminal) == tui_hash and terminal[:6] == b"\x7fELF\x02\x01" and
            terminal[18:20] == b"\x3e\0", "development TUI pin")
    home = Path(tempfile.mkdtemp(prefix="installed-rust-", dir=Path.home())).resolve()
    try:
        (home / "tui").write_bytes(terminal)
        (home / "tui").chmod(0o700)
        for name, entries in verified.items():
            target = home / name
            target.mkdir(mode=0o700)
            for file, data in entries.items():
                with (target / file).open("xb") as stream:
                    stream.write(data)
                (target / file).chmod(0o644 if file.endswith(".json") else 0o755)
        (home / "tmp").mkdir(mode=0o700)
        service = home / "services/demo"
        service.mkdir(parents=True)
        (service / "service.json").write_text(json.dumps(
            dict(id="demo", name="Native Demo", executable=str(fixture.resolve(strict=True)), args=["sleep"])))
        env = dict(PATH="", HOME=str(home), TMPDIR=str(home / "tmp"))
        runs = []
        credentials = tuple(secrets.token_hex(32) for _ in range(3))
        prior_replies = {}
        for name in ("prior", "current", "prior"):
            routes = None
            if name == "current" and catalog_tui is not None:
                from installed_routes import provision
                client = home / "installed-routes-catalog"
                client.mkdir(mode=0o700)
                cli_image = provision(client, "@cli", candidates[name]["cli"], verified[name])
                image = provision(client, "@tui", catalog_tui, {"service-lasso-tui": terminal})
                routes = dict(image=image, cli_image=cli_image, launcher=home / name / "service-lasso",
                              env=dict(env, SERVICE_LASSO_WORKSPACE_ROOT=str(client / "workspace"),
                                       SERVICE_LASSO_SERVICES_ROOT=str(client / "services")))
            for file, data in verified[name].items():
                require(read(home / name / file, LIMIT) == data, "changed executable")
            hashes = {key: digest(verified[name][key]) for key in COMPONENTS}
            require(read(home / "tui", LIMIT) == terminal, "TUI changed")
            try:
                from installed_recovery import Custody
                hashes.update(tui=tui_hash, fixture=digest(read(fixture, LIMIT)))
                hashes["launcher"] = digest(verified[name]["service-lasso"])
                with Custody() as custody:
                    result = exercise(home, home / name, candidates[name], env,
                                      credentials, prior_replies, hashes, custody, routes=routes)
                if routes is not None:
                    result["catalogLaunch"] = {"cli": candidates[name]["cli"]["sha256"],
                                               "tui": catalog_tui["sha256"]}
                runs.append(result)
            except Exception as exc:
                print(json.dumps(dict(qualified=False, completed=len(runs), failed=name,
                                      error=type(exc).__name__)), file=sys.stderr)
                raise
    except BaseException:
        print("Retained failed isolated rehearsal", home, file=sys.stderr)
        raise
    shutil.rmtree(home)
    return dict(qualified=False, kind="source-archives", target="linux-x64", runs=runs, tuiDevelopment=tui_hash,
                checks=["rest", "mcp-read", "mcp-denial", "cli-list", "cli-denial", "start-stop", "replay", "live-tui", "worker-recovery", "eof"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--pins", required=True, type=Path)
    parser.add_argument("--fixture", required=True, type=Path)
    parser.add_argument("--tui", required=True, type=Path)
    parser.add_argument("--tui-sha256", required=True)
    options = parser.parse_args()
    print(json.dumps(rehearse(decode(read(options.pins, 16384)), options.fixture, options.tui, options.tui_sha256)))
