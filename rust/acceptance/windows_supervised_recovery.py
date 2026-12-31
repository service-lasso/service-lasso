"""Supplemental packaged gateway retained-owner proof in a generated Windows root.

This does not establish that the installed launcher implements supervisor recovery.
"""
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
from urllib.parse import quote, urlsplit

from windows_owned_job import OwnedJob
from windows_process_handles import Held, child, parents
import windows_reconnected
import windows_retained_protocol
import windows_workspace_snapshot


def require(value, reason):
    if not value:
        raise ValueError(reason)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(home, output, sources, pins, host, inputs, verify_sources):
    """Run only after earlier generated-process Jobs have positively exited."""
    core, bins, target = sources / "core", home / "bin", output / "drivers"
    state = target / "debug/state-fixture.exe"
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(core / "rust/state/Cargo.toml"),
                    "--target-dir", str(target), "--bin", "state-fixture"], cwd=core, check=True, timeout=1200)
    inputs.native(state.read_bytes(), host)
    state_sha = digest(state)
    root = home / "supervised-gateway"
    root.mkdir()
    workspace, config, services = root / "workspace", root / "config", root / "services"
    for path in (workspace, config):
        subprocess.run([str(state), str(path), "create"], cwd=root, check=True, timeout=30,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fixture = target / "debug/lasso-process-fixture.exe"
    inputs.native(fixture.read_bytes(), host)
    fixture_sha = digest(fixture)
    demo = services / "demo"; demo.mkdir(parents=True)
    action = dict(mode="command", nativeSubcommandsSha256=fixture_sha, requiresConfirmation=True,
                  args=["task-next"], timeoutSeconds=20, requiredState="running")
    (demo / "service.json").write_text(json.dumps(dict(id="demo", name="demo", executable=str(fixture),
                                                        args=["sleep"], actions=dict(reload=action))))
    expected = inputs.core(pins["core"], host)
    for name, sha in expected.items():
        require(digest(bins / name) == sha, "supervised image identity")
    gateway_path, worker_path = bins / "lasso-gateway.exe", bins / "lasso-api.exe"
    custodian_path, launcher = bins / "lasso-process-custodian.exe", bins / "service-lasso.exe"
    cli = Path((home / "services/@cli/installed-path").read_text())
    tui = Path((home / "services/@tui/installed-path").read_text())
    require(digest(cli) == pins["cli"]["binarySha256"] and digest(tui) == pins["tui"]["binarySha256"],
            "supervised client identity")
    baseline_raw = (output / "private-client-baseline.json").read_bytes()
    keyboard = json.loads((output / "keyboard-progress.json").read_bytes())
    require(hashlib.sha256(baseline_raw).hexdigest() == keyboard["clientBaselineSha256"], "client baseline identity")
    windows_partial = __import__("windows_partial_progress")
    windows_partial.validate(keyboard, verify_sources())
    require(fixture_sha == keyboard["fixture"], "supervised fixture identity")
    baseline = json.loads(baseline_raw)
    require(type(baseline) is dict and set(baseline) == {"cache", "catalog"}, "client baseline")
    token = secrets.token_hex(32)
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home),
               SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=secrets.token_hex(32))
    argv = [str(gateway_path), str(workspace), str(services), str(custodian_path), str(worker_path)]
    original, successor, wrong = (secrets.token_bytes(32) for _ in range(3))
    job, handles, reader, retained_terminal = None, [], None, None
    terminal_thread, terminal_process = None, None

    def launch(key, prior=None, fixed_port=None):
        nonlocal job, handles, reader
        profile = dict(env, LASSO_SUPERVISED_HTTP="resume-v1" if prior else "start-v1")
        command = argv if fixed_port is None else [*argv, "--port", str(fixed_port), "--port-policy", "fixed"]
        job = OwnedJob(command, cwd=root, env=profile, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        owner = job.process
        held = Held(owner.pid, gateway_path, expected["lasso-gateway.exe"], terminate_access=True); handles.append(held)
        owner.stdin.write(key + (prior or b"")); owner.stdin.flush()
        events = queue.Queue()
        def read():
            try:
                while True:
                    line = owner.stdout.readline(8193)
                    if not line: break
                    events.put(line)
            finally:
                events.put(None)
        reader = threading.Thread(target=read, daemon=True); reader.start()
        line = events.get(timeout=40)
        require(line is not None and len(line) <= 8192 and line.endswith(b"\n")
                and all(secret not in line and secret.hex().encode() not in line for secret in (original, successor, wrong))
                and token.encode() not in line, "supervised readiness frame")
        ready = json.loads(line)
        require(ready.get("event") == "ready", "supervised readiness")
        url = urlsplit(ready["api"])
        require(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port
                and not (url.path or url.query or url.fragment or url.username or url.password), "supervised endpoint")
        worker = child(held, ready["pid"], worker_path, expected["lasso-api.exe"]); handles.append(worker)
        return owner, held, ready, url

    def finish(owner, *, crash=False):
        nonlocal job, handles, reader
        if crash:
            handles[0].verify_image(gateway_path, expected["lasso-gateway.exe"])
            require(owner.poll() is None, "supervised original lifetime")
            owner.kill()
            require(owner.wait(timeout=30) != 0, "supervised crash exit")
            job.abort(handles); job = None
        else:
            owner.stdin.close()
            require(owner.wait(timeout=40) == 0, "supervised close")
            job.wait_empty(handles, 30); job.close(); job = None
        reader.join(timeout=5)
        require(not reader.is_alive(), "supervised event reader")
        owner.stdout.close()
        for held in reversed(handles): held.close()
        handles = []

    def request(url, path, body=None):
        conn = http.client.HTTPConnection("127.0.0.1", url.port, timeout=15)
        try:
            conn.request("POST" if body is not None else "GET", path,
                         json.dumps(body) if body is not None else None,
                         {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
            response = conn.getresponse(); raw = response.read(1048577)
            require(response.status == 200 and len(raw) <= 1048576 and token.encode() not in raw, "supervised HTTP")
            return json.loads(raw)
        finally:
            conn.close()

    try:
        owner, gateway, ready, url = launch(original)
        require(request(url, "/api/health")["status"] == "ok", "supervised health")
        service_pid = request(url, "/api/services/demo/start", {"confirm": True})["state"]["pid"]
        custodian = None
        for pid, ppid in parents().items():
            if ppid == gateway.pid and pid != ready["pid"]:
                try:
                    custodian = child(gateway, pid, custodian_path, expected["lasso-process-custodian.exe"])
                    break
                except (OSError, ValueError):
                    pass
        require(custodian is not None, "supervised custodian identity"); handles.append(custodian)
        service = child(custodian, service_pid, fixture, fixture_sha); handles.append(service)
        runs = workspace / ".service-lasso/native-state/services/run/demo"
        run_dir, = [p for p in runs.iterdir() if len(p.name) == 64 and p.is_dir()]
        data = run_dir / "data"; (data / "first").write_bytes(b"ok")
        require(not (data / "effects").exists(), "supervised prior effect")
        replay_file = root / "private-replay.json"
        driver_env = dict(env, WIN_RELOAD_HOME=str(home), WIN_RELOAD_CONFIG_HOME=str(config),
                          WIN_REPLAY_CAPTURE=str(replay_file),
                          WIN_RELOAD_LAUNCHER=str(launcher), WIN_RELOAD_TUI=str(tui),
                          WIN_RELOAD_LAUNCHER_SHA=digest(launcher), WIN_RELOAD_TUI_SHA=pins["tui"]["binarySha256"],
                          RELOAD_TEST_ORIGIN=ready["api"], RELOAD_TEST_ADMIN_TOKEN=token, RELOAD_TEST_SERVICE="demo",
                          RELOAD_TEST_COLUMNS="80", RELOAD_TEST_ROWS="24", WIN_RELOAD_HOLD="0",
                          WIN_RELOAD_PHASE="before-replacement")
        driver = Path(__file__).with_name("windows_reload_driver.py")
        terminal = OwnedJob([sys.executable, "-I", "-B", str(driver), str(home / "tui-tests/reload_core.py"), str(launcher)],
                            cwd=home, env=driver_env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            stdout, stderr = terminal.process.communicate(timeout=90)
            require(terminal.process.returncode == 0 and not stderr and len(stdout) <= 4096
                    and token.encode() not in stdout, "supervised keyboard")
            require(json.loads(stdout) == dict(action="service_reload", status="succeeded", executePosts=1,
                                               nativeKeyboard=True, terminalRestored=True, columns=80, rows=24),
                    "supervised keyboard result")
            terminal.wait_empty([], 15); terminal.close(); terminal = None
        finally:
            if terminal is not None: terminal.abort([])
        require((data / "effects").read_bytes() == b"x" and not service.exited(0)
                and replay_file.is_file() and not replay_file.is_symlink() and replay_file.stat().st_size <= 65536,
                "supervised effect")
        replay = json.loads(replay_file.read_bytes())
        require(set(replay) == {"path", "body", "response"}
                and replay["path"] == "/api/operator/v2/services/demo/execute"
                and set(replay["body"]) == {"planId", "expectedRevision", "idempotencyKey", "confirmationId", "confirmationResponse"}
                and replay["response"]["data"]["kind"] == "accepted", "supervised replay capture")
        operation_id = replay["response"]["data"]["operation"]["operationId"]
        require(type(operation_id) is str and bool(operation_id), "supervised replay identity")
        require(request(url, "/api/services/demo/stop", {"confirm": True})["state"]["running"] is False,
                "supervised service stop")
        require(service.exited(10000), "supervised service exit")
        # A separate owned terminal remains alive while the old gateway Job
        # exits; its relay observes actual failed and resumed requests.
        retained_driver = Path(__file__).with_name("windows_retained_terminal.py")
        retained_terminal = OwnedJob([sys.executable, "-I", "-B", str(retained_driver)], cwd=home,
                                     env=driver_env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        terminal_events = queue.Queue()
        terminal_process = retained_terminal.process
        def terminal_reader():
            try:
                while True:
                    line = terminal_process.stdout.readline(4097)
                    if not line: break
                    terminal_events.put(line)
            finally:
                terminal_events.put(None)
        terminal_thread = threading.Thread(target=terminal_reader, daemon=True); terminal_thread.start()
        def terminal_event(timeout):
            nonlocal retained_terminal
            event = terminal_events.get(timeout=timeout)
            if event is not None:
                return windows_retained_protocol.validate(event)
            terminal_process.wait(timeout=10)
            # EOF from the root alone is insufficient: dispose the whole
            # owned terminal Job before draining any inherited stderr pipe.
            retained_terminal.abort([]); retained_terminal = None
            terminal_thread.join(timeout=5)
            require(not terminal_thread.is_alive(), "retained terminal reader")
            raw = terminal_process.stderr.read(4097)
            allowed = {"origin", "token", "initial request", "loss command", "resume command", "loss unobserved",
                       "resume unobserved", "terminal lifetime", "relay shutdown", "launcher exited before terminal identity",
                       "native terminal identity unavailable", "terminal exited before observation", "terminal capture limit",
                       "terminal credential disclosure", "terminal deadline demo", "terminal deadline current", "terminal deadline predicate",
                       "terminal exit deadline", "terminal exit or restoration", "ConPTY reader did not join",
                       "OSError", "KeyError", "AssertionError", "TimeoutError", "other"}
            try:
                diagnostic = json.loads(raw)
                require(len(raw) <= 4096 and type(diagnostic) is dict and set(diagnostic) == {"stage", "reason"}
                        and diagnostic["stage"] == "retained-terminal" and diagnostic["reason"] in allowed,
                        "retained terminal diagnostic")
                reason = diagnostic["reason"]
            except (ValueError, TypeError, KeyError):
                reason = "other"
            raise ValueError("retained terminal reason " + reason)
        require(terminal_event(40) == b"READY\n", "retained terminal readiness")
        locator = (workspace / ".service-lasso/native-instance.json").read_bytes()
        require(original not in locator and original.hex().encode() not in locator, "supervisor key disclosure")
        finish(owner, crash=True)
        require(retained_terminal.process.poll() is None, "retained terminal lifetime")
        retained_terminal.process.stdin.write(b"OBSERVE_LOSS\n"); retained_terminal.process.stdin.flush()
        require(terminal_event(30) == b"LOSS\n", "retained terminal loss")
        before = windows_workspace_snapshot.snapshot(workspace)
        # Wrong prior key must fail without altering the generated workspace.
        job = OwnedJob(argv, cwd=root, env=dict(env, LASSO_SUPERVISED_HTTP="resume-v1"),
                       stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        denied = job.process
        denied_held = Held(denied.pid, gateway_path, expected["lasso-gateway.exe"]); handles.append(denied_held)
        denied_out, _ = denied.communicate(successor + wrong, timeout=40)
        require(denied.returncode != 0 and not denied_out, "supervised wrong owner refusal")
        job.wait_empty(handles, 15); job.close(); job = None
        denied_held.close(); handles.clear()
        require(windows_workspace_snapshot.snapshot(workspace) == before, "supervised refusal changed workspace")
        prior_port = url.port
        owner, gateway, ready, url = launch(successor, original, prior_port)
        require(ready["api"] == f"http://127.0.0.1:{prior_port}", "retained endpoint")
        require(retained_terminal.process.poll() is None, "retained terminal lifetime")
        retained_terminal.process.stdin.write(b"OBSERVE_RESUME\n"); retained_terminal.process.stdin.flush()
        terminal_row = terminal_event(40)
        require(terminal_row is not None and len(terminal_row) <= 4096, "retained terminal response")
        terminal_result = json.loads(terminal_row)
        require(terminal_result == dict(sameTerminal=True, observedLoss=True, freshReconnect=True,
                                        refreshKeySent=True, terminalRestored=True, columns=80, rows=24),
                "retained terminal result")
        retained_terminal.process.stdin.close()
        require(retained_terminal.process.wait(timeout=20) == 0, "retained terminal exit")
        retained_terminal.wait_empty([], 15); retained_terminal.close(); retained_terminal = None
        terminal_thread.join(timeout=5); require(not terminal_thread.is_alive(), "retained terminal reader")
        require(terminal_events.get_nowait() is None and not terminal_process.stderr.read(4097),
                "retained terminal output")
        terminal_process.stdout.close(); terminal_process.stderr.close()
        terminal_thread, terminal_process = None, None
        require((workspace / ".service-lasso/native-instance.json").read_bytes() != locator, "supervised locator rotation")
        replayed = request(url, replay["path"], replay["body"])
        require(replayed["data"]["kind"] == "accepted"
                and replayed["data"]["operation"]["operationId"] == operation_id, "supervised exact replay")
        deadline = time.monotonic() + 20
        terminal = None
        while time.monotonic() < deadline:
            terminal = request(url, "/api/operator/v2/operations/" + quote(operation_id, safe=""))["data"]["operation"]
            require(terminal["operationId"] == operation_id, "supervised replay identity")
            if terminal["status"] in ("succeeded", "failed", "cancelled", "unknown"):
                break
            time.sleep(.05)
        require(terminal is not None and terminal["status"] == "succeeded"
                and (data / "effects").read_bytes() == b"x", "supervised replay terminal")
        cli_reopened = windows_reconnected.verify(lambda path: request(url, path), data, home, launcher, cli, tui,
                                                   pins, env, token, ready["api"], baseline)
        finish(owner)
        require((data / "first").read_bytes() == b"ok" and (data / "effects").read_bytes() == b"x",
                "supervised post-shutdown replay effect")
        require(digest(state) == state_sha and digest(fixture) == fixture_sha, "supervised fixture drift")
        for name, sha in expected.items():
            require(digest(bins / name) == sha, "supervised image drift")
        verify_sources()
        return dict(qualified=False, scope=host + "-packaged-gateway-supervised-development", oldJobEmpty=True, oldJobDisposition="disposed-after-gateway-exit",
                    stateFixture=state_sha, wrongOwnerRefusedUnchanged=True, keyboardExactlyOnce=True, retainedData=True, exactReplayStable=True,
                    completedEffectUnchanged=True, clientCacheUnchanged=True, clientCatalogUnchanged=True,
                    cliReconnected=cli_reopened, launcherRecoveryQualified=False)
    finally:
        try:
            if retained_terminal is not None:
                retained_terminal.abort([])
            if terminal_thread is not None:
                terminal_thread.join(timeout=5)
                require(not terminal_thread.is_alive(), "retained terminal reader")
                terminal_process.stdout.close(); terminal_process.stderr.close()
        finally:
            if job is not None:
                job.abort(handles)
            if reader is not None:
                reader.join(timeout=5)
                require(not reader.is_alive(), "supervised cleanup reader")
            for held in reversed(handles): held.close()
