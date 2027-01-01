"""Interrupt a real packaged gateway's signed trial in a generated Windows root."""
import hashlib
import http.client
import json
import os
from pathlib import Path
import queue
import secrets
import subprocess
import sys
import threading
import time
from urllib.parse import urlsplit

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat
from windows_owned_job import OwnedJob
from windows_process_handles import Held, child, parents
from windows_update_signing import signed


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(home, output, sources, pins, host, inputs):
    core = sources / "core"
    target = output / "drivers"
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(core / "rust/state/Cargo.toml"),
                    "--target-dir", str(target), "--bin", "state-fixture"], cwd=core, check=True, timeout=1200)
    state_tool = target / "debug/state-fixture.exe"
    inputs.native(state_tool.read_bytes(), host)
    state_tool_sha = digest(state_tool)
    hold_source = Path(__file__).with_name("fixtures") / "hold_update.rs"
    source_sha = digest(hold_source)
    hold = target / "debug/hold-update.exe"
    subprocess.run(["rustc", "--edition=2024", str(hold_source), "-o", str(hold)], cwd=core,
                   check=True, timeout=120)
    candidate = hold.read_bytes(); inputs.native(candidate, host)
    candidate_sha = hashlib.sha256(candidate).hexdigest()
    root = home / "interrupted-update"
    root.mkdir()
    install, workspace, catalog = root / "installation", root / "workspace", root / "catalog"
    client_config = root / "client-config"
    for path in (install, workspace, client_config):
        subprocess.run([str(state_tool), str(path), "create"], cwd=root, check=True, timeout=30,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    demo = catalog / "demo"; demo.mkdir(parents=True)
    bins = home / "bin"
    gateway_path, worker_path = bins / "lasso-gateway.exe", bins / "lasso-api.exe"
    custodian_path = bins / "lasso-process-custodian.exe"
    fixture = target / "debug/lasso-process-fixture.exe"
    fixture_sha = digest(fixture)
    action = dict(mode="command", nativeSubcommandsSha256=fixture_sha, requiresConfirmation=True,
                  args=["task-next"], timeoutSeconds=20, requiredState="running")
    (demo / "service.json").write_text(json.dumps(dict(id="demo", name="demo", executable=str(fixture),
                                                        args=["sleep"], actions=dict(reload=action))))
    key = Ed25519PrivateKey.generate()
    enrollment = root / "enrollment.json"
    enrollment.write_text(json.dumps(dict(root=str(install), channel="stable", revoked=[],
        keys={"fixture": list(key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw))})))
    platform = {"win32-x64": "windows-x86_64", "win32-arm64": "windows-aarch64"}[host]
    baseline_sha, baseline = signed(key, 1, worker_path.read_bytes(), pins["core"]["revision"], platform, int(time.time()))
    (install / "baseline.json").write_text(json.dumps(baseline))
    (install / "policy.json").write_text('{"automatic":false}')
    token = secrets.token_hex(32)
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home),
               SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=secrets.token_hex(32))
    argv = [str(gateway_path), str(workspace), str(catalog), str(custodian_path), str(worker_path), str(enrollment)]
    job = None
    owner = None
    thread = None
    handles = []
    stage, primary, reopen_substage = "preparation", None, None
    def launch():
        nonlocal job, owner, thread
        job = OwnedJob(argv, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        owner = job.process
        q = queue.Queue()
        def reader():
            try:
                while True:
                    line = owner.stdout.readline(8193)
                    if not line:
                        break
                    q.put(line)
            finally:
                q.put(None)
        thread = threading.Thread(target=reader, daemon=True); thread.start()
        gateway = Held(owner.pid, gateway_path, digest(gateway_path)); handles.append(gateway)
        return q, gateway
    def event(q, wanted, timeout=30):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            raw = q.get(timeout=max(.01, deadline - time.monotonic()))
            require(raw is not None, "update-eof")
            require(len(raw) <= 8192 and raw.endswith(b"\n") and token.encode() not in raw, "update event frame")
            row = json.loads(raw)
            if row.get("event") == wanted:
                return row
        raise ValueError("update event deadline")
    def snapshot():
        folder = install / ".service-lasso/native-state"
        first = json.loads((folder / "state.json").read_bytes())
        accepted = json.loads((folder / "accepted.json").read_bytes())
        require(json.dumps(first, sort_keys=True) == json.dumps(accepted, sort_keys=True), "unsettled update state")
        return first["documents"]["core-update-v1"]
    try:
        stage = "baseline-startup"
        events, gateway = launch()
        ready = event(events, "ready")
        url = urlsplit(ready["api"])
        require(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
                and not (url.path or url.query or url.fragment or url.username or url.password), "update endpoint")
        versions = install / ".service-lasso/native-state/versions"
        baseline_path = versions / (baseline_sha + ".exe")
        old_worker = child(gateway, ready["pid"], baseline_path, baseline_sha); handles.append(old_worker)
        def request(path, body=None):
            conn = http.client.HTTPConnection("127.0.0.1", url.port, timeout=15)
            try:
                conn.request("POST" if body is not None else "GET", path,
                             json.dumps(body) if body is not None else None,
                             {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
                response = conn.getresponse(); raw = response.read(1048577)
                require(response.status == 200 and len(raw) <= 1048576 and token.encode() not in raw, "update HTTP")
                return json.loads(raw)
            finally:
                conn.close()
        service_pid = request("/api/services/demo/start", {"confirm": True})["state"]["pid"]
        custodian = None
        for pid, parent in parents().items():
            if parent == gateway.pid and pid != old_worker.pid:
                try:
                    custodian = child(gateway, pid, custodian_path, digest(custodian_path))
                    break
                except (OSError, ValueError):
                    pass
        require(custodian is not None, "update custodian ownership"); handles.append(custodian)
        service = child(custodian, service_pid, fixture, fixture_sha); handles.append(service)
        runs = workspace / ".service-lasso/native-state/services/run/demo"
        run, = [p for p in runs.iterdir() if len(p.name) == 64 and p.is_dir()]
        data = run / "data"; (data / "first").write_bytes(b"ok")
        require(not (data / "effects").exists(), "update fixture prior effect")
        tui_file = Path((home / "services/@tui/installed-path").read_text())
        launcher = bins / "service-lasso.exe"
        replay_file = root / "private-replay.json"
        env_driver = dict(env, WIN_RELOAD_HOME=str(home), WIN_RELOAD_CONFIG_HOME=str(client_config),
                          WIN_REPLAY_CAPTURE=str(replay_file), WIN_RELOAD_LAUNCHER=str(launcher),
                          WIN_RELOAD_TUI=str(tui_file), WIN_RELOAD_LAUNCHER_SHA=digest(launcher),
                          WIN_RELOAD_TUI_SHA=pins["tui"]["binarySha256"], RELOAD_TEST_ORIGIN=ready["api"],
                          RELOAD_TEST_ADMIN_TOKEN=token, RELOAD_TEST_SERVICE="demo", RELOAD_TEST_COLUMNS="80",
                          RELOAD_TEST_ROWS="24", WIN_RELOAD_HOLD="0", WIN_RELOAD_PHASE="before-replacement")
        driver = Path(__file__).with_name("windows_reload_driver.py")
        stage = "pre-interruption-effect"
        terminal_job = OwnedJob([sys.executable, "-I", "-B", str(driver), str(home / "tui-tests/reload_core.py"),
                                 str(launcher)], cwd=home, env=env_driver, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            stdout, stderr = terminal_job.process.communicate(timeout=90)
            require(terminal_job.process.returncode == 0 and not stderr and len(stdout) <= 4096
                    and token.encode() not in stdout, "pre-interruption keyboard effect")
            expected = dict(action="service_reload", status="succeeded", executePosts=1, nativeKeyboard=True,
                            terminalRestored=True, columns=80, rows=24)
            require(json.dumps(json.loads(stdout), sort_keys=True) == json.dumps(expected, sort_keys=True),
                    "pre-interruption effect receipt")
            terminal_job.wait_empty([], 15); terminal_job.close(); terminal_job = None
        finally:
            if terminal_job is not None:
                terminal_job.abort([])
        require((data / "effects").read_bytes() == b"x" and replay_file.is_file()
                and not replay_file.is_symlink() and replay_file.stat().st_size <= 65536, "pre-interruption effect")
        replay = json.loads(replay_file.read_bytes())
        require(set(replay) == {"path", "body", "response"} and replay["path"] == "/api/operator/v2/services/demo/execute"
                and set(replay["body"]) == {"planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"}
                and replay["response"]["data"]["kind"] == "accepted", "replay capture")
        operation_id = replay["response"]["data"]["operation"]["operationId"]
        require(isinstance(operation_id, str) and operation_id, "replay identity")
        stage = "activation"
        sha, offer = signed(key, 2, candidate, os.environ["TEST_SOURCE_SHA"], platform, int(time.time()))
        require(sha == candidate_sha and sha != baseline_sha, "update candidate")
        (install / (sha + ".download")).write_bytes(candidate)
        (install / "offer.json").write_text(json.dumps(offer))
        event(events, "available")
        (install / "policy.json").write_text('{"automatic":true}')
        marker = versions / "held-trial.marker"
        deadline = time.monotonic() + 30
        while not marker.is_file() and time.monotonic() < deadline:
            require(not gateway.exited(0), "gateway exited before trial")
            time.sleep(.01)
        require(marker.is_file() and not marker.is_symlink() and marker.stat().st_size <= 16, "held trial marker")
        candidate_pid = int(marker.read_text().strip())
        trial_worker = child(gateway, candidate_pid, versions / (candidate_sha + ".exe"), candidate_sha)
        handles.append(trial_worker)
        require(old_worker.exited(1000) and not trial_worker.exited(0), "trial worker lifetime")
        journal = snapshot()
        require(journal["trial"] == offer and journal["active"] == baseline and not service.exited(0),
                "durable interrupted trial")
        stage = "crash"
        gateway.verify_image(gateway_path, digest(gateway_path))
        owner.kill()  # Popen retains the original process handle; never reopen by PID.
        require(gateway.exited(10000), "interrupted gateway exit")
        job.abort(handles); job = None
        # After every prior owner has exited, the committed trial must still
        # be present; a completed rollback before the crash cannot pass.
        stopped_journal = snapshot()
        require(stopped_journal["trial"] == offer and stopped_journal["active"] == baseline,
                "trial did not remain interrupted")
        thread.join(timeout=5); require(not thread.is_alive(), "interrupted event reader")
        owner.stdout.close()
        for handle in reversed(handles):
            handle.close()
        handles.clear()
        # Preserve the signed offer while preventing another polling attempt.
        (install / "offer.json").rename(install / "interrupted-offer.retained.json")
        stage = "reopen"
        reopen_substage = "gateway-acquisition"
        events, reopened = launch()
        reopen_substage = "ready-event"
        recovered = event(events, "ready")
        reopen_substage = "baseline-child"
        restored = child(reopened, recovered["pid"], baseline_path, baseline_sha); handles.append(restored)
        reopen_substage = "journal"
        journal = snapshot()
        require(journal["trial"] is None and journal["active"] == baseline and candidate_sha in journal["quarantine"],
                "trial recovery state")
        reopen_substage = "replay"
        url = urlsplit(recovered["api"])
        require(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
                and not (url.path or url.query or url.fragment or url.username or url.password), "recovered endpoint")
        replayed = request(replay["path"], replay["body"])
        require(replayed["data"]["kind"] == "accepted" and replayed["data"]["operation"]["operationId"] == operation_id,
                "replay identity")
        reopen_substage = "data"
        require(request("/api/health")["status"] == "ok" and (data / "first").read_bytes() == b"ok"
                and (data / "effects").read_bytes() == b"x", "recovered data or replay")
        require(digest(state_tool) == state_tool_sha and digest(hold_source) == source_sha and digest(hold) == candidate_sha,
                "interruption fixture drift")
        return dict(qualified=False, scope=host + "-packaged-gateway-interrupted-trial",
                    coreArchive=pins["core"]["sha256"], source=pins["core"]["revision"],
                    testSource=os.environ["TEST_SOURCE_SHA"],
                    baseline=baseline_sha, candidate=candidate_sha, holdSource=source_sha, stateFixture=state_tool_sha,
                    trialRecorded=True, candidateOwned=True, priorJobEmpty=True, baselineRestored=True,
                    retainedData=True, noReplay=True, remaining=["signed-channel-operator-continuity", "full-interruption-matrix"])
    except BaseException as error:
        allowed = {"update-eof", "update event frame", "update event deadline", "update endpoint",
                   "update custodian ownership", "pre-interruption effect receipt", "pre-interruption effect",
                   "held trial marker", "trial worker lifetime", "durable interrupted trial",
                   "interrupted gateway exit", "trial did not remain interrupted", "interrupted event reader",
                   "trial recovery state", "recovered endpoint", "replay capture", "replay identity", "recovered data or replay", "interruption fixture drift"}
        reason = ("event-timeout" if isinstance(error, queue.Empty)
                  else str(error) if isinstance(error, ValueError) and str(error) in allowed
                  else "json-invalid" if isinstance(error, json.JSONDecodeError)
                  else "key-missing" if isinstance(error, KeyError)
                  else "type-invalid" if isinstance(error, TypeError)
                  else "os-error" if isinstance(error, OSError) else "other")
        primary = dict(stage=stage, reason=reason)
        raise
    finally:
        cleanup = []
        owner_code = None
        if job is not None:
            try:
                if owner.stdin and not owner.stdin.closed:
                    owner.stdin.close()
                owner_code = owner.wait(timeout=40)
                if owner_code != 0:
                    cleanup.append("owner-exit-nonzero")
            except (OSError, subprocess.TimeoutExpired):
                cleanup.append("owner-exit-unconfirmed")
            try:
                job.wait_empty(handles, 15); job.close(); job = None
            except BaseException:
                cleanup.append("tree-exit-unconfirmed")
                if job is not None:
                    try:
                        job.abort(handles); job = None
                        cleanup.append("forced-job-cleanup")
                    except BaseException:
                        cleanup.append("forced-cleanup-unconfirmed")
        if thread is not None:
            thread.join(timeout=5)
            if thread.is_alive():
                cleanup.append("reader-exit-unconfirmed")
            elif owner is not None and owner.stdout:
                owner.stdout.close()
        for handle in reversed(handles):
            try:
                handle.close()
            except OSError:
                cleanup.append("handle-close-failed")
        if primary is not None or cleanup:
            diagnostic = dict(primary=primary, cleanup=cleanup, ownerExitCode=owner_code,
                              stderrClass="not-captured", fixtureDisposition="ephemeral-not-exported")
            (output / "interrupted-diagnostic.json").write_text(json.dumps(diagnostic), encoding="utf-8")
            if primary is not None and primary["stage"] == "reopen":
                import windows_interrupted_substage
                windows_interrupted_substage.write(output / "interrupted-substage.json", reopen_substage)
        if primary is None and cleanup:
            raise ValueError("owned interruption cleanup failed")
