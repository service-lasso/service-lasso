"""Bounded native startup comparison, not an installed qualification receipt."""
import hashlib
import json
import os
from pathlib import Path
import queue
import runpy
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
from urllib.parse import urlsplit

RECIPE = Path(__file__).resolve().parents[1]
recipe = runpy.run_path(str(RECIPE / "scripts/installed-hosts.py"))
recipe["REVISIONS"]["core"] = "fe28a9213e00c75c9e323b9426e0a6c1e84f7e3c"
sys.path.insert(0, str(RECIPE / "rust/acceptance"))
import installed_windows_inputs as inputs
from windows_owned_job import OwnedJob
from windows_process_handles import Held


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compare(sources, output, target):
    core = sources / "core"
    source = recipe["REVISIONS"]["core"]
    test_source = os.environ["TEST_SOURCE_SHA"]
    require(recipe["run"](RECIPE, "git", "rev-parse", "HEAD") == test_source
            and not recipe["run"](RECIPE, "git", "status", "--porcelain", "--untracked-files=all"), "test source")
    require(recipe["run"](core, "git", "rev-parse", "HEAD") == source
            and not recipe["run"](core, "git", "status", "--porcelain", "--untracked-files=all"), "Core source")
    native = json.loads(subprocess.check_output([sys.executable, "-B", RECIPE / "scripts/installed-windows-host.py", target], text=True))
    output.mkdir()
    pin = recipe["build"](sources, output, "core", target)
    hashes = inputs.core(pin, target)
    payload = inputs.files(Path(pin["path"]).read_bytes())
    bins = output / "bin"; bins.mkdir()
    for name, (raw, _) in payload.items():
        (bins / name).write_bytes(raw)
    for name, value in hashes.items():
        require(digest(bins / name) == value, "staged image")
    drivers = output / "drivers"
    for crate, binary in (("process", "lasso-process-fixture"), ("state", "state-fixture")):
        subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(core / f"rust/{crate}/Cargo.toml"),
                        "--target-dir", str(drivers), "--bin", binary], cwd=core, check=True, timeout=1200)
    fixture, state_tool = (drivers / f"debug/{name}.exe" for name in ("lasso-process-fixture", "state-fixture"))
    for path in (fixture, state_tool):
        inputs.native(path.read_bytes(), target)
    fixture_sha, state_sha = digest(fixture), digest(state_tool)
    def case(kind):
        home = Path(tempfile.mkdtemp(prefix="installed-routes-", dir=Path.home())).resolve()
        job = None; held = None
        try:
            services, workspace = home / "services", home / "workspace"
            demo = services / "demo"; demo.mkdir(parents=True)
            (demo / "service.json").write_text(json.dumps(dict(id="demo", name="demo", executable=str(fixture), args=["sleep"])))
            for role in ("@cli", "@tui"):
                directory = services / role; directory.mkdir()
                (directory / "service.json").write_bytes((core / "services" / role / "service.json").read_bytes())
            if kind == "private-created":
                helper_env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "TEMP", "TMP") if k in os.environ}
                helper_env["PATH"] = ""
                result = subprocess.run([str(state_tool), str(workspace), "create"], cwd=home, env=helper_env,
                                        capture_output=True, timeout=30)
                require(result.returncode == 0, "private workspace creation")
            else:
                workspace.mkdir()
            (workspace / ".service-lasso-operators").mkdir()
            token, observer = secrets.token_hex(32), secrets.token_hex(32)
            env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
            env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home),
                       SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=observer, LASSO_MCP_READ_TOKEN=secrets.token_hex(32))
            launcher = bins / "service-lasso.exe"
            job = OwnedJob([str(launcher), "serve", "--noautostart", "--services-root", str(services),
                            "--workspace-root", str(workspace)], cwd=home, env=env, stdin=subprocess.PIPE,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            owner = job.process; events = queue.Queue(); error_class = []
            def stdout():
                try:
                    while True:
                        line = owner.stdout.readline(8193)
                        if not line:
                            break
                        events.put(line)
                finally:
                    events.put(None)
            def stderr():
                generic = b"Service Lasso could not launch the verified client. Check the catalog, explicit connection and prepared release."
                found = other = False; length = 0
                while True:
                    line = owner.stderr.readline(8193)
                    if not line:
                        break
                    length += len(line)
                    if line.strip() == generic:
                        found = True
                    else:
                        other = True
                error_class.append("oversize" if length > 65536 else "other" if other else "generic-refusal" if found else "empty")
            out_thread = threading.Thread(target=stdout, daemon=True); err_thread = threading.Thread(target=stderr, daemon=True)
            out_thread.start(); err_thread.start()
            try:
                try:
                    held = Held(owner.pid, launcher, hashes["service-lasso.exe"])
                except (OSError, ValueError):
                    held = None
                try:
                    line = events.get(timeout=40)
                    if line is None:
                        readiness = "output-eof"
                    else:
                        value = json.loads(line)
                        url = urlsplit(value["api"])
                        require(len(line) <= 8192 and token.encode() not in line and url.scheme == "http"
                                and url.hostname == "127.0.0.1" and url.port and not (url.path or url.query or url.fragment), "ready frame")
                        readiness = "ready"
                except queue.Empty:
                    readiness = "timeout"
                except (ValueError, KeyError, TypeError):
                    readiness = "invalid-frame"
                owner.stdin.close()
                try:
                    code = owner.wait(timeout=40)
                except subprocess.TimeoutExpired:
                    code = None
                try:
                    job.wait_empty([held] if held else [], 15); job.close(); job = None
                    tree = "empty"
                except BaseException:
                    job.abort([held] if held else []); job = None
                    tree = "forced-cleanup"
                out_thread.join(timeout=5); err_thread.join(timeout=5)
                require(not out_thread.is_alive() and not err_thread.is_alive(), "reader closure")
                owner.stdout.close(); owner.stderr.close()
                return dict(workspace=kind, readiness=readiness, launcherIdentity="held" if held else "unobserved", ownerExitCode=code,
                            stderrClass=error_class[0] if error_class else "unavailable", tree=tree)
            finally:
                if job is not None:
                    job.abort([held] if held else [])
                if held:
                    held.close()
        finally:
            if job is None:
                shutil.rmtree(home)
    rows = [case("inherited-cache"), case("private-created")]
    require(digest(fixture) == fixture_sha and digest(state_tool) == state_sha
            and recipe["run"](core, "git", "rev-parse", "HEAD") == source
            and not recipe["run"](core, "git", "status", "--porcelain", "--untracked-files=all")
            and recipe["run"](RECIPE, "git", "rev-parse", "HEAD") == test_source
            and not recipe["run"](RECIPE, "git", "status", "--porcelain", "--untracked-files=all"), "source drift")
    return dict(qualified=False, scope="native-windows-startup-diagnostic", target=target, host=native,
                testSourceRevision=test_source, coreRevision=source, coreArchive=pin["sha256"],
                fixture=fixture_sha, stateFixture=state_sha, runId=os.environ["GITHUB_RUN_ID"],
                runAttempt=os.environ["GITHUB_RUN_ATTEMPT"], catalog="checked-in-no-installed-archives",
                cases=rows, fixtureDisposition="generated-roots-removed-after-job-exit")


if __name__ == "__main__":
    try:
        if len(sys.argv) != 4:
            raise ValueError("arguments")
        print(json.dumps(compare(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
    except BaseException:
        print("Native startup diagnostic failed without a qualifying receipt.", file=sys.stderr)
        raise SystemExit(1)
