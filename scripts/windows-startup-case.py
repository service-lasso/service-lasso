"""One disposable startup diagnostic case; output is a closed receipt only."""
import http.client
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import threading
from urllib.parse import urlsplit

RECIPE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
from windows_startup_matrix import CASES
import windows_owned_job
from windows_process_handles import Held

ADMIN = "qualification-owner-000000000000000000000000"
OBSERVER = "qualification-reader-00000000000000000000000"


def main():
    config = json.loads(os.environ["WIN_STARTUP_CASE"])
    name = config["case"]
    if name not in CASES:
        raise ValueError("case")
    factors = CASES[name]
    home = Path(config["home"]).resolve(strict=True)
    if not home.parent.samefile(Path.home()) or not home.name.startswith(("native-core-proof-", "installed-routes-")):
        raise ValueError("generated home")
    source, fixture, state_tool, staged = (Path(config[k]).resolve(strict=True) for k in ("core", "fixture", "state", "staged"))
    installed = home / "installed"; installed.mkdir(mode=0o700)
    for path in staged.iterdir():
        if not path.is_file() or path.is_symlink():
            raise ValueError("staged image")
        shutil.copyfile(path, installed / path.name)
    executable = installed / "service-lasso.exe"
    env = {"PATH": "", "HOME": str(home), "USERPROFILE": str(home),
           "SERVICE_LASSO_CANDIDATE_VERSION": "cannot-spoof-compiled-version"}
    for key in ("SystemRoot", "SYSTEMROOT", "TEMP", "TMP"):
        if key in os.environ:
            env[key] = os.environ[key]
    staging = home / "staging"; staging.mkdir(mode=0o700)
    env.update(TMPDIR=str(staging), TEMP=str(staging), TMP=str(staging))
    if factors["temp"] == "home":
        env.pop("TMPDIR", None)
        env.update(TEMP=str(home), TMP=str(home))
    for word in ("--version", "--help"):
        result = subprocess.run([str(executable), word], cwd=home, env=env, capture_output=True, timeout=10)
        if result.returncode != 0 or (word == "--version" and result.stdout.decode().strip() != config["version"]):
            raise ValueError("information control")
    workspace = home / factors["workspaceName"]
    if workspace.exists() or (home / "workspace").exists():
        raise ValueError("workspace not fresh")
    for words in (("unknown",), ("serve", "--unknown"), ("serve", "--port", "0"), ("serve", "--port-policy", "unknown")):
        result = subprocess.run([str(executable), *words], cwd=home, env=env, capture_output=True, timeout=10)
        if result.returncode == 0 or result.stdout or workspace.exists() or (home / "workspace").exists():
            raise ValueError("invalid command control")
    services = home / "services"; demo = services / "demo"; demo.mkdir(parents=True)
    (demo / "service.json").write_text(json.dumps(dict(id="demo", name="Demo", executable=str(fixture), args=["sleep"])))
    if factors["catalog"]:
        for role in ("@cli", "@tui"):
            directory = services / role; directory.mkdir()
            (directory / "service.json").write_bytes((source / "services" / role / "service.json").read_bytes())
    if factors["workspace"] == "private":
        result = subprocess.run([str(state_tool), str(workspace), "create"], cwd=home, env=env, capture_output=True, timeout=30)
        if result.returncode != 0:
            raise ValueError("private workspace creation")
    elif factors["workspace"] == "existing":
        workspace.mkdir()
    cache = workspace / ".service-lasso-operators"
    if factors["cache"] == "python":
        cache.mkdir()
    elif factors["cache"] == "product":
        temporary = services / "@cli"; temporary.mkdir()
        (temporary / "service.json").write_text('{"id":"@cli"}')
        client_env = dict(env, SERVICE_LASSO_WORKSPACE_ROOT=str(workspace), SERVICE_LASSO_SERVICES_ROOT=str(services))
        result = subprocess.run([str(executable), "cli", "--core-url", "http://127.0.0.1:1", "service", "list", "--json"],
                                cwd=home, env=client_env, capture_output=True, timeout=15, creationflags=0x200)
        if result.returncode == 0 or result.stdout or not cache.is_dir() or list(cache.iterdir()):
            raise ValueError("product cache setup")
        (temporary / "service.json").unlink(); temporary.rmdir()
    active = dict(env, SERVICE_LASSO_API_TOKEN=ADMIN, LASSO_OBSERVER_TOKEN=OBSERVER)
    if factors["mcp"]:
        active["LASSO_MCP_READ_TOKEN"] = "qualification-mcp-reader-0000000000000000000"
    args = [str(executable), "serve", "--noautostart", "--services-root", str(services), "--workspace-root", str(workspace)]
    inner = None
    if factors["job"]:
        # The outer supervisor already owns this Python process and its tree.
        # Add a process group to the suspended launch without changing product args.
        original = subprocess.Popen
        def grouped(*args, creationflags=0, **kwargs):
            return original(*args, creationflags=creationflags | 0x200, **kwargs)
        subprocess.Popen = grouped
        try:
            inner = windows_owned_job.OwnedJob(args, cwd=home, env=active, stdin=subprocess.PIPE,
                                               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        finally:
            subprocess.Popen = original
        owner = inner.process
    else:
        owner = subprocess.Popen(args, cwd=home, env=active, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, creationflags=0x200)
    events, classes = queue.Queue(), []
    def read_stdout():
        try:
            while True:
                line = owner.stdout.readline(8193)
                if not line:
                    break
                events.put(line)
        finally:
            events.put(None)
    def read_stderr():
        allowed = ((b"could not launch the verified client", "launcher-refusal"),
                   (b"nonportable path component", "nonportable-component"),
                   (b"directory identity mismatch or alias", "catalog-identity"),
                   (b"invalid name or enabled", "catalog-name"),
                   (b"catalog admission or verification failed", "catalog-admission"),
                   (b"invalid or corrupt state", "state-corrupt"), (b"unsafe path", "unsafe-path"),
                   (b"access is denied", "access-denied"), (b"address already in use", "address-in-use"),
                   (b"system cannot find the file", "missing-file"), (b"permission denied", "permission-denied"),
                   (b"workspace journal refused", "workspace-journal"),
                   (b"requires a distinct identity", "credential-identity"))
        categories, length = set(), 0
        while True:
            line = owner.stderr.readline(8193)
            if not line:
                break
            length += len(line)
            matches = [label for fragment, label in allowed if fragment in line.lower()]
            categories.update(matches or ["other"])
        if length > 65536:
            categories.add("oversize")
        classes.append(sorted(categories) if categories else ["empty"])
    out_thread = threading.Thread(target=read_stdout, daemon=True); err_thread = threading.Thread(target=read_stderr, daemon=True)
    out_thread.start(); err_thread.start()
    held = None
    try:
        try:
            held = Held(owner.pid, executable, config["launcherSha"])
        except (OSError, ValueError):
            pass
        try:
            line = events.get(timeout=20)
            if line is None:
                readiness, health = "output-eof", "unavailable"
            else:
                value = json.loads(line); url = urlsplit(value["api"])
                if (len(line) > 8192 or ADMIN.encode() in line or url.scheme != "http" or url.hostname != "127.0.0.1"
                        or not url.port or url.path or url.query or url.fragment):
                    raise ValueError("frame")
                conn = http.client.HTTPConnection("127.0.0.1", url.port, timeout=5)
                try:
                    conn.request("GET", "/api/health", headers={"x-service-lasso-admin-token": ADMIN})
                    response = conn.getresponse(); body = response.read(1048577)
                    data = json.loads(body)
                    health = "passed" if response.status == 200 and data["api"]["version"] == config["version"] else "failed"
                finally:
                    conn.close()
                readiness = "ready"
        except queue.Empty:
            readiness, health = "timeout", "unavailable"
        except (ValueError, TypeError, KeyError, OSError):
            readiness, health = "invalid-frame-or-health", "failed"
        owner.stdin.close()
        try:
            code = owner.wait(timeout=20)
        except subprocess.TimeoutExpired:
            code = None
        inner_tree = "not-applicable"
        if inner is not None:
            try:
                inner.wait_empty([held] if held else [], 10); inner.close(); inner = None
                inner_tree = "empty"
            except BaseException:
                inner_tree = "unconfirmed"
        out_thread.join(timeout=5); err_thread.join(timeout=5)
        readers = not out_thread.is_alive() and not err_thread.is_alive()
        if readers:
            owner.stdout.close(); owner.stderr.close()
        return dict(case=name, readiness=readiness, health=health, launcherIdentity="held" if held else "unobserved",
                    ownerExitCode=code, stderrClasses=classes[0] if classes else ["unavailable"],
                    readersClosed=readers, innerTree=inner_tree)
    finally:
        if held:
            held.close()


if __name__ == "__main__":
    try:
        print(json.dumps(main()))
    except BaseException as error:
        allowed = {"case", "generated home", "staged image", "information control", "workspace not fresh",
                   "invalid command control", "private workspace creation", "product cache setup"}
        reason = (str(error) if isinstance(error, ValueError) and str(error) in allowed
                  else type(error).__name__ if type(error).__name__ in {"OSError", "TimeoutExpired"} else "other")
        print(json.dumps(dict(error="case-failed", reason=reason)))
        raise SystemExit(1)
