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
sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_startup_matrix import CASES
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
        prefix = CASES[kind]["rootPrefix"]
        home = Path(tempfile.mkdtemp(prefix=prefix, dir=Path.home())).resolve()
        config = dict(case=kind, home=str(home), core=str(core), fixture=str(fixture), state=str(state_tool),
                      staged=str(bins), version=pin["version"], launcherSha=hashes["service-lasso.exe"])
        env = {k: os.environ[k] for k in ("SystemRoot", "SYSTEMROOT", "WINDIR", "TEMP", "TMP", "USERPROFILE", "PATH")
               if k in os.environ}
        env["WIN_STARTUP_CASE"] = json.dumps(config)
        job = None
        script = RECIPE / "scripts/windows-startup-case.py"
        argv = [sys.executable, "-I", "-B", str(script)]
        if CASES[kind]["outerJob"]:
            job = OwnedJob(argv, cwd=home, env=env, stdin=subprocess.DEVNULL,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            proc = job.process
        else:
            # The control matches the original direct parent rather than
            # acquiring an additional Job. It runs last; no tree-exit claim
            # or deletion of its generated root is made.
            proc = subprocess.Popen(argv, cwd=home, env=env, stdin=subprocess.DEVNULL,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            try:
                stdout, stderr = proc.communicate(timeout=150)
            except subprocess.TimeoutExpired:
                if job is not None:
                    job.abort([]); job = None
                else:
                    proc.kill(); proc.wait(timeout=10)
                stdout, stderr = b"", b""
            if proc.returncode == 0 and not stderr and 0 < len(stdout) <= 8192:
                row = json.loads(stdout)
                require(set(row) == {"case", "readiness", "health", "launcherIdentity", "ownerExitCode",
                                    "stderrClasses", "readersClosed", "innerTree"} and row["case"] == kind
                        and row["readiness"] in {"ready", "output-eof", "timeout", "invalid-frame-or-health"}
                        and row["health"] in {"passed", "failed", "unavailable"}
                        and row["launcherIdentity"] in {"held", "unobserved"}
                        and (row["ownerExitCode"] is None or type(row["ownerExitCode"]) is int)
                        and type(row["readersClosed"]) is bool
                        and row["innerTree"] in {"not-applicable", "empty", "unconfirmed"}, "case receipt")
                allowed = {"launcher-refusal", "nonportable-component", "catalog-identity", "catalog-name",
                           "catalog-admission", "state-corrupt", "unsafe-path", "access-denied", "address-in-use",
                           "missing-file", "permission-denied", "workspace-journal", "credential-identity",
                           "other", "oversize", "empty", "unavailable"}
                require(type(row["stderrClasses"]) is list and set(row["stderrClasses"]) <= allowed, "stderr classes")
                row["caseError"] = "none"
            else:
                reasons = {"case", "generated home", "staged image", "information control", "workspace not fresh",
                           "invalid command control", "private workspace creation", "product cache setup", "OSError", "TimeoutExpired", "other"}
                try:
                    failure = json.loads(stdout)
                    reason = failure["reason"] if set(failure) == {"error", "reason"} and failure["error"] == "case-failed" and failure["reason"] in reasons else "other"
                except (ValueError, TypeError, KeyError):
                    reason = "other"
                row = dict(case=kind, readiness="case-failed", health="unavailable", launcherIdentity="unobserved",
                           ownerExitCode=None, stderrClasses=["unavailable"], readersClosed=False,
                           innerTree="unconfirmed", caseError=reason)
            if job is not None:
                try:
                    job.wait_empty([], 15); job.close(); job = None
                    row["outerTree"] = "empty"
                except BaseException:
                    job.abort([]); job = None
                    row["outerTree"] = "forced-cleanup"
            elif CASES[kind]["outerJob"]:
                row["outerTree"] = "forced-cleanup"
            else:
                row["outerTree"] = "not-observed"
            row["cachePrivacy"] = "not-applicable" if CASES[kind]["cache"] == "absent" else "unverified"
            clean = (row["readiness"] == "ready" and row["health"] == "passed"
                     and row["ownerExitCode"] == 0 and row["readersClosed"] is True
                     and row["innerTree"] in ("not-applicable", "empty") and row["outerTree"] == "empty")
            if clean:
                shutil.rmtree(home)
            row["fixtureDisposition"] = "removed-after-confirmed-exit" if clean else "ephemeral-not-exported"
            return row
        finally:
            if job is not None:
                job.abort([])
    rows = [case(name) for name in CASES]
    require(digest(fixture) == fixture_sha and digest(state_tool) == state_sha
            and recipe["run"](core, "git", "rev-parse", "HEAD") == source
            and not recipe["run"](core, "git", "status", "--porcelain", "--untracked-files=all")
            and recipe["run"](RECIPE, "git", "rev-parse", "HEAD") == test_source
            and not recipe["run"](RECIPE, "git", "status", "--porcelain", "--untracked-files=all"), "source drift")
    return dict(qualified=False, scope="native-windows-startup-diagnostic", target=target, host=native,
                testSourceRevision=test_source, coreRevision=source, coreArchive=pin["sha256"],
                fixture=fixture_sha, stateFixture=state_sha, runId=os.environ["GITHUB_RUN_ID"],
                runAttempt=os.environ["GITHUB_RUN_ATTEMPT"], catalog="checked-in-roles-no-installed-archives",
                cases=rows, fixtureDisposition="per-case-dispositions")


if __name__ == "__main__":
    try:
        if len(sys.argv) != 4:
            raise ValueError("arguments")
        print(json.dumps(compare(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).absolute(), sys.argv[3])))
    except BaseException:
        print("Native startup diagnostic failed without a qualifying receipt.", file=sys.stderr)
        raise SystemExit(1)
