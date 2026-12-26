"""#2546 · Actual pinned Rust packages, disposable keyboard reload only."""
import http.client
import json
import platform
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile

from installed_rust import LIMIT, decode, digest, read, ready, require, same, verify
from installed_suite import stage


def get_test_sources(directory, repo, revision):
    require(repo.is_absolute() and len(revision) == 40, "test checkout")
    for name in ("reload_core.py", "service_mutations.py", "pty_screen.py"):
        source = subprocess.run(["git", "--no-replace-objects", "-C", repo, "cat-file", "blob",
                                 f"{revision}:rust/tests/{name}"], check=True,
                                capture_output=True, timeout=10).stdout
        require(0 < len(source) < 262144, "terminal test source")
        (directory / name).write_bytes(source)


def request(port, admin, path, body=None):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        headers = {"Authorization": "Bearer " + admin, "Content-Type": "application/json"}
        client.request("POST" if body else "GET", path,
                       json.dumps(body) if body else None, headers)
        result = client.getresponse()
        raw = result.read(1048577)
        require(result.status == 200 and len(raw) <= 1048576 and admin.encode() not in raw,
                "reload HTTP response")
        return decode(raw)
    finally:
        client.close()


def visit(root, installed, tui, fixture, cols, rows):
    home = root / str(cols)
    home.mkdir(mode=0o700)
    (home / "tmp").mkdir(mode=0o700)
    work, services = home / "workspace", home / "services"
    reload_action = dict(mode="command", nativeSubcommandsSha256=digest(read(fixture, LIMIT)),
                         requiresConfirmation=True, args=["task-next"], timeoutSeconds=20,
                         requiredState="running")
    for name in ("demo", "missing"):
        folder = services / name
        folder.mkdir(parents=True)
        manifest = dict(id=name, name=name, executable=str(fixture), args=["sleep"])
        if name == "demo":
            manifest["actions"] = dict(reload=reload_action)
        (folder / "service.json").write_text(json.dumps(manifest))
    env = dict(PATH="", HOME=str(home), TMPDIR=str(home / "tmp"))
    admin = secrets.token_hex(32)
    owner = subprocess.Popen(
        [installed / "service-lasso", "serve", "--noautostart", "--services-root",
         services, "--workspace-root", work], cwd=home, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=dict(env, SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=secrets.token_hex(32),
                 LASSO_MCP_READ_TOKEN=secrets.token_hex(32)))
    try:
        api, port, _ = ready(owner)
        request(port, admin, "/api/services/missing/start", {"confirm": True})
        path = "/api/operator/v2/services/missing/lifecycle-availability"
        grants = request(port, admin, path)["data"]["mutationBindings"]
        missing, = [b for b in grants if b["actionId"] == "service_reload"]
        require(missing["availability"]["available"] is False and
                missing["availability"]["reasonCode"] == "dependency_blocked",
                "undeclared action")
        request(port, admin, "/api/services/missing/stop", {"confirm": True})
        pid = request(port, admin, "/api/services/demo/start", {"confirm": True})["state"]["pid"]
        require(type(pid) is int and pid > 0, "actual supervised owner")
        runs = work / ".service-lasso/native-state/services/run/demo"
        run, = [p for p in runs.iterdir() if len(p.name) == 64 and p.is_dir()]
        data = run / "data"
        with (data / "first").open("xb") as output:
            output.write(b"ok")
        require(not (data / "effects").exists(), "unexpected prior effect")
        trial = subprocess.run(
            [sys.executable, "-E", "-B", "-s", root / "reload_core.py", tui],
            cwd=home, capture_output=True, timeout=45,
            env=dict(env, RELOAD_TEST_ORIGIN=api, RELOAD_TEST_ADMIN_TOKEN=admin,
                     RELOAD_TEST_SERVICE="demo", RELOAD_TEST_COLUMNS=str(cols),
                     RELOAD_TEST_ROWS=str(rows)))
        require(trial.returncode == 0 and not trial.stderr and len(trial.stdout) < 4096,
                "keyboard journey")
        expected = dict(action="service_reload", status="succeeded", executePosts=1,
                        nativeKeyboard=True, terminalRestored=True, columns=cols, rows=rows)
        require(same(decode(trial.stdout), expected), "keyboard receipt")
        after = request(port, admin, "/api/dashboard/services/demo")
        require(after["service"]["runtimeHealth"]["pid"] == pid, "owner changed")
        request(port, admin, "/api/services/demo/stop", {"confirm": True})
    finally:
        owner.stdin.close()
        try:
            require(owner.wait(timeout=25) == 0, "unconfirmed shutdown")
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=10)
            raise
        finally:
            owner.stdout.close()
    require(read(data / "effects", 16) == b"x", "expected exactly one append")
    return dict(expected, stableOwner=True, effects=1, closed=True, undeclaredDenied=True)


def run(pins, repo):
    require(platform.system() == "Linux" and platform.machine() == "x86_64", "host")
    require(sys.flags.optimize == 0, "assertions required")
    root = Path(tempfile.mkdtemp(prefix="installed-reload-", dir=Path.home())).resolve()
    try:
        tui = stage(pins["tui"], root)
        pair = pins["releases"]["current"]
        installed = root / "bin"
        installed.mkdir(mode=0o700)
        fixture = "lasso-process-fixture"
        pin = pins["fixtures"][fixture]
        binary = read(Path(pin["path"]), LIMIT)
        require(digest(binary) == pin["sha256"] and binary[:6] == b"\x7fELF\x02\x01"
                and binary[18:20] == b"\x3e\0", "pinned native fixture")
        payload = verify(pair) | {fixture: binary}
        for name, data in payload.items():
            path = installed / name
            with path.open("xb") as stream:
                stream.write(data)
            path.chmod(0o400 if name.endswith(".json") else 0o500)
        get_test_sources(root, repo, pins["tui"]["revision"])
        results = []
        for cols, rows in [(80, 24), (120, 36)]:
            results.append(visit(root, installed, Path(tui["path"]), installed / fixture, cols, rows))
            require(all(read(installed / k, LIMIT) == v for k, v in payload.items())
                    and digest(read(Path(tui["path"]), LIMIT)) == tui["sha256"], "changed image")
    except BaseException:
        print("Retained private reload trial", root, file=sys.stderr)
        raise
    shutil.rmtree(root)
    return dict(qualified=False, scope="linux-x64-installed-reload", runs=results,
                coreArchive=pair["core"]["sha256"], tuiArchive=pins["tui"]["sha256"],
                processFixture=digest(binary))


if __name__ == "__main__":
    require(len(sys.argv) == 3, "trusted pins and TUI repository required")
    print(json.dumps(run(decode(read(Path(sys.argv[1]), 65536)), Path(sys.argv[2]))))
