"""Isolated installed Windows keyboard reload using the pinned TUI test logic."""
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

from windows_process_handles import Held, child, parents
from windows_owned_job import OwnedJob
import windows_installed_cli
import windows_diagnostics
import windows_partial_progress
import windows_workspace_snapshot
import windows_tui_config_fixture
import windows_reload_key_evidence
from windows_reload_effects import require_effect


def require(value, message):
    if not value:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def execute(home, output, sources, pin, host, inputs, producer, verify_sources):
    core, repo = sources / "core", sources / "tui"
    config = windows_tui_config_fixture.prepare(home)
    bins = home / "bin"
    bins.mkdir()
    expected_images = inputs.core(pin["core"], host)
    archive = Path(pin["core"]["path"]).read_bytes()
    require(hashlib.sha256(archive).hexdigest() == pin["core"]["sha256"], "core archive drift")
    held = inputs.files(archive)
    for name, (raw, _) in held.items():
        with (bins / name).open("xb") as stream:
            stream.write(raw)
    for name, expected in expected_images.items():
        require(digest(bins / name) == expected, "staged Core identity")
    launcher = bins / "service-lasso.exe"
    helper_dir = output / "drivers"
    subprocess.run(["cargo", "build", "--locked", "--manifest-path", str(core / "rust/process/Cargo.toml"),
                    "--target-dir", str(helper_dir), "--bin", "lasso-process-fixture"], cwd=core,
                   check=True, timeout=1200)
    fixture = helper_dir / "debug/lasso-process-fixture.exe"
    inputs.native(fixture.read_bytes(), host)
    fixture_sha = digest(fixture)
    cli_file = Path((home / "services/@cli/installed-path").read_text())
    require(cli_file.is_file() and digest(cli_file) == pin["cli"]["binarySha256"], "CLI cache identity")
    tui_file = Path((home / "services/@tui/installed-path").read_text())
    require(tui_file.is_file() and digest(tui_file) == pin["tui"]["binarySha256"], "TUI cache identity")
    tests = home / "tui-tests"
    tests.mkdir()
    for name in ("reload_core.py", "pty_screen.py"):
        raw = subprocess.check_output(["git", "--no-replace-objects", "-C", str(repo), "cat-file", "blob",
                                       pin["tui"]["revision"] + ":rust/tests/" + name], timeout=15)
        require(0 < len(raw) < 262144, "TUI test source")
        (tests / name).write_bytes(raw)
    services, workspace = home / "runtime-services", home / "runtime-workspace"
    services.mkdir()
    client_catalog = home / "services"
    require(client_catalog.is_dir() and client_catalog != services, "separate client catalog")
    catalog_before = {str(path.relative_to(client_catalog)): digest(path) for path in client_catalog.rglob("*") if path.is_file()}
    require(catalog_before, "empty cold client catalog")
    client_workspace = home / "workspace"
    require(client_workspace.is_dir() and client_workspace != workspace, "separate client workspace")
    client_cache = client_workspace / ".service-lasso-operators"
    require(client_cache.is_dir(), "cold client cache")
    cache_before = {str(path.relative_to(client_cache)): digest(path) for path in client_cache.rglob("*") if path.is_file()}
    require(cache_before, "empty cold client cache")
    demo = services / "demo"
    demo.mkdir()
    action = dict(mode="command", nativeSubcommandsSha256=fixture_sha, requiresConfirmation=True,
                  args=["task-next"], timeoutSeconds=20, requiredState="running")
    (demo / "service.json").write_text(json.dumps(dict(id="demo", name="demo", executable=str(fixture),
                                                        args=["sleep"], actions=dict(reload=action))))
    token, observer, mcp = (secrets.token_hex(32) for _ in range(3))
    env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT") if k in os.environ}
    env.update(PATH="", HOME=str(home), USERPROFILE=str(home), TEMP=str(home), TMP=str(home),
               SERVICE_LASSO_API_TOKEN=token, LASSO_OBSERVER_TOKEN=observer, LASSO_MCP_READ_TOKEN=mcp)
    job = OwnedJob([str(launcher), "serve", "--noautostart", "--services-root", str(services),
                    "--workspace-root", str(workspace)], cwd=home, env=env, stdin=subprocess.PIPE,
                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    owner = job.process
    def readers(process):
        events, errors = queue.Queue(), []
        def read_stdout():
            try:
                while True:
                    line = process.stdout.readline(8193)
                    if not line:
                        break
                    events.put(line)
            finally:
                events.put(None)
        def read_stderr():
            generic = b"Service Lasso could not launch the verified client. Check the catalog, explicit connection and prepared release."
            found, other, length = False, False, 0
            while True:
                line = process.stderr.readline(8193)
                if not line:
                    break
                length += len(line)
                if line.strip() == generic:
                    found = True
                else:
                    other = True
            errors.append("oversize" if length > 65536 else "other" if other else "generic-refusal" if found else "empty")
        stdout_thread = threading.Thread(target=read_stdout, daemon=True)
        stderr_thread = threading.Thread(target=read_stderr, daemon=True)
        stdout_thread.start(); stderr_thread.start()
        return events, errors, stdout_thread, stderr_thread
    lines, errors, thread, error_thread = readers(owner)
    handles = []
    stage, primary = "startup", None
    progress = None
    progress_binding = None
    before_reopen = None
    try:
        line = lines.get(timeout=40)
        require(line is not None, "readiness-eof")
        require(len(line) <= 8192 and line.endswith(b"\n") and token.encode() not in line, "readiness frame")
        ready = json.loads(line)
        url = urlsplit(ready["api"])
        require(url.scheme == "http" and url.hostname == "127.0.0.1" and url.port and
                not (url.path or url.query or url.fragment or url.username or url.password), "readiness endpoint")
        launcher_held = Held(owner.pid, launcher, digest(launcher)); handles.append(launcher_held)
        gateway = None
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and gateway is None:
            for path in home.glob("service-lasso-components-*/bundle/lasso-gateway.exe"):
                for pid, ppid in parents().items():
                    if ppid == owner.pid:
                        try:
                            gateway = child(launcher_held, pid, path, expected_images["lasso-gateway.exe"],
                                            terminate_access=True)
                            break
                        except (OSError, ValueError):
                            pass
                if gateway is not None:
                    break
            if gateway is None:
                time.sleep(.02)
        require(gateway is not None, "gateway ownership")
        handles.append(gateway)
        component_root = gateway.expected_path.parent
        worker = child(gateway, ready["pid"], component_root / "lasso-api.exe", expected_images["lasso-api.exe"],
                       terminate_access=True); handles.append(worker)
        def request(path, body=None, credential=token, expected=200):
            connection = http.client.HTTPConnection("127.0.0.1", url.port, timeout=15)
            try:
                data = json.dumps(body) if body is not None else None
                connection.request("POST" if body is not None else "GET", path, data,
                                   {"Authorization": "Bearer " + credential, "Content-Type": "application/json"})
                response = connection.getresponse(); raw = response.read(1048577)
                require(response.status == expected and len(raw) <= 1048576
                        and all(secret.encode() not in raw for secret in (token, observer, mcp)), "HTTP response")
                return json.loads(raw)
            finally:
                connection.close()
        stage = "clients"
        require(request("/api/health")["status"] == "ok", "REST read")
        require([row["id"] for row in request("/api/services")["services"]] == ["demo"], "runtime service selection")
        request("/api/services/demo/start", {"confirm": True}, observer, 403)
        def rpc(method, params):
            result = request("/api/mcp", dict(jsonrpc="2.0", id=1, method=method, params=params), mcp)
            require(result.get("id") == 1 and result.get("jsonrpc") == "2.0", "MCP envelope")
            return result["result"]
        require(rpc("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                      clientInfo=dict(name="windows-installed-proof", version="1")))["protocolVersion"]
                == "2025-11-25", "MCP initialization")
        rows = rpc("tools/call", dict(name="service_lasso_list_services", arguments={}))
        require(any(row.get("id") == "demo" for row in rows["structuredContent"]["services"]), "MCP read")
        denied = rpc("tools/call", dict(name="service_lasso_start_service", arguments=dict(serviceId="demo")))
        require(denied.get("isError") is True, "MCP denial")
        cli_good = windows_installed_cli.exercise(home, launcher, digest(launcher), cli_file,
                                                  pin["cli"]["binarySha256"], ready["api"], env, token, denied=False)
        cli_denied = windows_installed_cli.exercise(home, launcher, digest(launcher), cli_file,
                                                    pin["cli"]["binarySha256"], ready["api"], env,
                                                    secrets.token_hex(32), denied=True)
        service_pid = request("/api/services/demo/start", {"confirm": True})["state"]["pid"]
        require(type(service_pid) is int and service_pid > 1, "service identity")
        custodian = None
        for pid, ppid in parents().items():
            if ppid == gateway.pid and pid != worker.pid:
                try:
                    custodian = child(gateway, pid, component_root / "lasso-process-custodian.exe",
                                      expected_images["lasso-process-custodian.exe"])
                    break
                except (OSError, ValueError):
                    pass
        require(custodian is not None, "custodian ownership"); handles.append(custodian)
        service = child(custodian, service_pid, fixture, fixture_sha); handles.append(service)
        runs = workspace / ".service-lasso/native-state/services/run/demo"
        run, = [p for p in runs.iterdir() if len(p.name) == 64 and p.is_dir()]
        data = run / "data"
        (data / "first").write_bytes(b"ok")
        require_effect(data, 0)
        stage = "keyboard-recovery"
        results = []
        relay_results = []
        baseline = None
        for index, (columns, rows, phase) in enumerate(((80, 24, "before-replacement"),
                                     (80, 24, "same-terminal-post-replacement"),
                                     (120, 36, "new-terminal-post-replacement"))):
            require_effect(data, index)
            relay_path = home / ("relay-proof-" + phase + ".json")
            require(not relay_path.exists(), "relay evidence exists")
            terminal_env = dict(env, WIN_RELOAD_HOME=str(home), WIN_RELOAD_CONFIG_HOME=str(config), WIN_RELAY_EVIDENCE=str(relay_path), WIN_RELOAD_LAUNCHER=str(launcher),
                                WIN_RELOAD_TUI=str(tui_file), WIN_RELOAD_LAUNCHER_SHA=digest(launcher),
                                WIN_RELOAD_TUI_SHA=pin["tui"]["binarySha256"], RELOAD_TEST_ORIGIN=ready["api"],
                                RELOAD_TEST_ADMIN_TOKEN=token, RELOAD_TEST_SERVICE="demo",
                                RELOAD_TEST_COLUMNS=str(columns), RELOAD_TEST_ROWS=str(rows),
                                WIN_RELOAD_HOLD="1" if phase == "same-terminal-post-replacement" else "0",
                                WIN_RELOAD_PHASE=phase)
            driver = Path(__file__).with_name("windows_reload_driver.py")
            terminal_job = OwnedJob([sys.executable, "-I", "-B", str(driver), str(tests / "reload_core.py"),
                                     str(launcher)], cwd=home, env=terminal_env, stdin=subprocess.PIPE,
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            try:
                if phase == "same-terminal-post-replacement":
                    markers = queue.Queue()
                    marker_reader = threading.Thread(target=lambda: markers.put(terminal_job.process.stdout.readline(64)), daemon=True)
                    marker_reader.start()
                    require(markers.get(timeout=30) == b"TERMINAL_READY\n", "terminal recovery readiness")
                    marker_reader.join(timeout=5)
                    require(not marker_reader.is_alive(), "terminal marker reader")
                    require_effect(data, 1)
                    worker.stop_child(gateway)
                    require(worker.exited(10000), "old worker exit")
                    deadline = time.monotonic() + 30
                    replacement = None
                    while time.monotonic() < deadline:
                        event = json.loads(lines.get(timeout=max(.01, deadline - time.monotonic())))
                        if event.get("event") == "recovered":
                            replacement = event
                            break
                    require(replacement is not None and type(replacement.get("epoch")) is int
                            and replacement["epoch"] > ready["epoch"] and type(replacement.get("pid")) is int
                            and replacement["pid"] != ready["pid"], "worker replacement")
                    successor = child(gateway, replacement["pid"], component_root / "lasso-api.exe",
                                      expected_images["lasso-api.exe"]); handles.append(successor)
                    require(not service.exited(0), "service exited during recovery")
                    snapshot = request("/api/services")["services"]
                    demo_row, = [row for row in snapshot if row["id"] == "demo"]
                    require(demo_row["lifecycle"]["pid"] == service_pid, "service ownership changed")
                    require_effect(data, 1)
                    terminal_job.process.stdin.write(b"RESUME\n"); terminal_job.process.stdin.flush()
                stdout, stderr = terminal_job.process.communicate(timeout=90)
                if terminal_job.process.returncode != 0:
                    allowed = {"launcher exited before terminal identity", "native terminal identity unavailable",
                               "terminal capture limit", "terminal credential disclosure", "terminal exited before observation",
                               "terminal observation deadline", "terminal deadline demo", "terminal deadline current",
                   "terminal deadline reload", "terminal deadline selected-demo", "terminal deadline confirmation-prompt", "terminal deadline succeeded",
                   "terminal deadline fresh-inventory", "terminal deadline confirmation-phrase", "terminal deadline predicate",
                   "terminal exit deadline", "terminal exit or restoration",
                               "ConPTY reader did not join", "process image path", "process image bytes or lifetime",
                               "not a live direct child", "changed child ancestry", "recovery handshake", "AssertionError", "OSError",
                               "TimeoutError", "KeyError", "other"}
                    try:
                        failure = json.loads(stderr)
                        require(set(failure) in ({"stage", "reason"}, {"stage", "reason", "preview", "recovery", "dimensions", "availability", "framing", "keyEvidence"})
                                and failure["stage"] == "keyboard" and failure["reason"] in allowed, "keyboard failure schema")
                        if "preview" in failure:
                            preview = failure["preview"]
                            require(type(preview) is dict and set(preview) == {"count", "statuses", "lifecycleCount", "lifecycleStatuses", "otherPreviewCount", "otherLifecycleCount", "custodyNotice", "lifecycleNotice", "menu", "current", "service"}
                                    and preview["count"] in {"zero", "one", "multiple", "unavailable"}
                                    and type(preview["statuses"]) is list
                                    and set(preview["statuses"]) <= {"success", "client-error", "server-error", "other"}
                                    and all(preview[k] in {"zero", "one", "multiple", "unavailable"}
                                            for k in ("lifecycleCount", "otherPreviewCount", "otherLifecycleCount"))
                                    and type(preview["lifecycleStatuses"]) is list
                                    and set(preview["lifecycleStatuses"]) <= {"success", "client-error", "server-error", "other"}
                                    and all(preview[k] in {"visible", "absent", "unavailable"} for k in ("custodyNotice", "lifecycleNotice", "menu", "current", "service"))
                                    and type(failure["availability"]) is list
                                    and set(failure["availability"]) <= {"available", "unavailable", "invalid"}
                                    and (failure["framing"] is None or
                                         type(failure["framing"]) is dict and set(failure["framing"]) == {"firstNonCsi", "outputSize"}
                                         and failure["framing"]["firstNonCsi"] in {"none", "osc", "charset", "incomplete-csi", "other-escape"}
                                         and failure["framing"]["outputSize"] in {"empty", "small", "medium", "large"})
                                    and failure["dimensions"] == [columns, rows]
                                    and failure["recovery"] == phase,
                                    "keyboard preview schema")
                            windows_reload_key_evidence.validate(failure['keyEvidence'])
                    except (ValueError, TypeError, KeyError):
                        failure = dict(stage="keyboard", reason="other")
                    (output / "keyboard-diagnostic.json").write_text(json.dumps(failure), encoding="utf-8")
                    raise ValueError("keyboard driver failed: " + failure["reason"])
                require(len(stdout) <= 4096 and not stderr and token.encode() not in stdout, "keyboard driver")
                terminal_job.wait_empty([], 15)
                terminal_job.close(); terminal_job = None
                result = json.loads(stdout)
                expected = dict(action="service_reload", status="succeeded", executePosts=1,
                                nativeKeyboard=True, terminalRestored=True, columns=columns, rows=rows)
                require(json.dumps(result, sort_keys=True) == json.dumps(expected, sort_keys=True), "keyboard result")
                require(windows_tui_config_fixture.leaf_state(config) == "directory", "generated config leaf unavailable")
                require(relay_path.is_file() and not relay_path.is_symlink() and relay_path.stat().st_size <= 1024, "relay evidence unavailable")
                relay = json.loads(relay_path.read_bytes())
                require(type(relay) is dict and relay == dict(phase=phase, dimensions=[columns, rows], demoPreview=1, reloadAction=1,
                                      demoTarget=1, demoExecute=1, otherTarget=0)
                        and all(type(relay[key]) is int for key in ("demoPreview", "reloadAction", "demoTarget", "demoExecute", "otherTarget"))
                        and all(type(value) is int for value in relay["dimensions"]), "relay evidence mismatch")
                relay_results.append(relay)
                require_effect(data, index + 1)
                require(not service.exited(0), "service continuity")
                if phase == "before-replacement":
                    baseline = result
                else:
                    results.append(result)
            finally:
                if terminal_job is not None:
                    terminal_job.abort([])
        for name, expected in expected_images.items():
            require(digest(bins / name) == expected, "changed staged Core image")
        require(digest(tui_file) == pin["tui"]["binarySha256"] and digest(cli_file) == pin["cli"]["binarySha256"]
                and digest(fixture) == fixture_sha, "changed test image")
        require_effect(data, 3)
        require(request("/api/services/demo/stop", {"confirm": True})["state"]["running"] is False,
                "service stop")
        # Crash only the verified direct gateway while its owned launcher is
        # still held. Do not reopen until the entire prior Job is empty and
        # every observed process handle has signalled exit.
        stage = "gateway-crash"
        try:
            prior_locator = windows_workspace_snapshot.read_native_locator(workspace)
        except (OSError, ValueError):
            # Preserve the completed keyboard checkpoint even when custody
            # observation is unavailable; no refusal claim follows from it.
            prior_locator = None
        gateway.stop_child(launcher_held)
        require(gateway.exited(10000), "old gateway exit")
        owner.stdin.close()
        require(owner.wait(timeout=40) != 0, "crashed gateway reported success")
        job.wait_empty(handles, 30)
        job.close(); job = None
        thread.join(timeout=5); error_thread.join(timeout=5)
        require(not thread.is_alive() and not error_thread.is_alive(), "prior gateway event reader")
        owner.stdout.close(); owner.stderr.close()
        for handle in reversed(handles):
            handle.close()
        handles.clear()
        require((data / "first").read_bytes() == b"ok", "pre-reopen data")
        require_effect(data, 3)
        require({str(path.relative_to(client_cache)): digest(path) for path in client_cache.rglob("*") if path.is_file()} == cache_before,
                "cold client cache changed")
        require({str(path.relative_to(client_catalog)): digest(path) for path in client_catalog.rglob("*") if path.is_file()} == catalog_before,
                "cold client catalog changed")
        results.sort(key=lambda row: row["columns"])
        baseline_raw = json.dumps(dict(cache=cache_before, catalog=catalog_before), sort_keys=True,
                                  separators=(",", ":")).encode()
        require(0 < len(baseline_raw) <= 1048576, "private client baseline")
        baseline_path = output / "private-client-baseline.json"
        with baseline_path.open("xb") as stream:
            stream.write(baseline_raw); stream.flush(); os.fsync(stream.fileno())
        baseline_sha = hashlib.sha256(baseline_raw).hexdigest()
        progress_binding = verify_sources()
        relay_row = dict(qualified=False, scope=host + "-relay-proof", host=host,
                         testSourceRevision=os.environ["TEST_SOURCE_SHA"], runId=os.environ["GITHUB_RUN_ID"],
                         runAttempt=os.environ["GITHUB_RUN_ATTEMPT"], coreRevision=pin["core"]["revision"],
                         coreArchive=pin["core"]["sha256"], gatewayImage=expected_images["lasso-gateway.exe"],
                         workerImage=expected_images["lasso-api.exe"], tuiRevision=pin["tui"]["revision"],
                         tuiArchive=pin["tui"]["sha256"], tuiImage=pin["tui"]["binarySha256"], phases=relay_results)
        progress = dict(qualified=False, scope=host + "-installed-keyboard-partial", host=host,
                        testSourceRevision=os.environ["TEST_SOURCE_SHA"], runId=os.environ["GITHUB_RUN_ID"],
                        runAttempt=os.environ["GITHUB_RUN_ATTEMPT"], coreRevision=pin["core"]["revision"],
                        cliRevision=pin["cli"]["revision"], tuiRevision=pin["tui"]["revision"],
                        coreArchive=pin["core"]["sha256"], cliArchive=pin["cli"]["sha256"], tuiArchive=pin["tui"]["sha256"],
                        launcherImage=digest(launcher), gatewayImage=expected_images["lasso-gateway.exe"],
                        workerImage=expected_images["lasso-api.exe"], cliImage=pin["cli"]["binarySha256"],
                        tuiImage=pin["tui"]["binarySha256"], fixture=fixture_sha, clientBaselineSha256=baseline_sha,
                        coldInstalls=2, baseline=baseline,
                        runs=results, cli=[cli_good, cli_denied], rest=["read", "denied"], mcp=["read", "denied"],
                        workerReplacement=dict(oldWorkerExited=True, replacement=True, serviceContinuity=True,
                                               retainedTerminal=True, postRecoveryKeyboard=True),
                        oldGatewayExited=True, priorJobEmpty=True, retainedData=True, clientCacheUnchanged=True,
                        clientCatalogUnchanged=True, priorCommandCustody="not-observed", priorLocator="not-observed", plainReopen="not-observed",
                        remaining=windows_partial_progress.REMAINING.copy(),
                        producer=producer.copy())
        windows_partial_progress.write(output / "keyboard-progress.json", progress, progress_binding)
        import windows_reload_relay_evidence
        windows_reload_relay_evidence.validate_receipt(relay_row, progress)
        relay_proof = output / "relay-proof.json"
        with relay_proof.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(relay_row, stream, separators=(",", ":"))
            stream.write("\n"); stream.flush(); os.fsync(stream.fileno())
        windows_reload_relay_evidence.validate_receipt(json.loads(relay_proof.read_bytes()), progress)
        require(prior_locator is not None, "prior locator unavailable")
        progress["priorLocator"] = windows_workspace_snapshot.prior_command_custody(workspace, gateway.pid, prior_locator)
        progress["priorCommandCustody"] = "exact-old-owner"
        windows_partial_progress.write(output / "keyboard-progress.json", progress, progress_binding)
        before_reopen = windows_workspace_snapshot.snapshot(workspace)
        # This new launch is deliberately sequenced after the proven empty job.
        # A fresh launcher has no authority to infer retained-supervisor continuity.
        stage = "reopen"
        job = OwnedJob([str(launcher), "serve", "--noautostart", "--services-root", str(services),
                        "--workspace-root", str(workspace)], cwd=home, env=env, stdin=subprocess.PIPE,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        owner = job.process
        lines, errors, thread, error_thread = readers(owner)
        line = lines.get(timeout=40)
        # A fresh ordinary launcher has no retained-supervisor authority.
        # Unexpected readiness is a refusal-control failure, never recovery.
        if line is not None:
            raise ValueError("unverified reopen unexpectedly ready")
        raise ValueError("reopen readiness eof")
    except BaseException as error:
        primary = windows_diagnostics.primary(stage, error)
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
                job.wait_empty(handles, 15)
                job.close(); job = None
            except BaseException:
                cleanup.append("tree-exit-unconfirmed")
                if job is not None:
                    try:
                        job.abort(handles); job = None
                        cleanup.append("forced-job-cleanup")
                    except BaseException:
                        cleanup.append("forced-cleanup-unconfirmed")
        thread.join(timeout=5); error_thread.join(timeout=5)
        if thread.is_alive() or error_thread.is_alive():
            cleanup.append("reader-exit-unconfirmed")
        else:
            owner.stdout.close(); owner.stderr.close()
        for handle in reversed(handles):
            try:
                handle.close()
            except OSError:
                cleanup.append("handle-close-failed")
        if (progress is not None and before_reopen is not None and primary is not None
                and primary.get("stage") == "reopen" and primary.get("reason") == "reopen readiness eof"
                and owner_code is not None and owner_code != 0 and cleanup == ["owner-exit-nonzero"]
                and errors == ["generic-refusal"]):
            try:
                require_effect(data, 3)
                if (windows_workspace_snapshot.snapshot(workspace) == before_reopen
                        and windows_workspace_snapshot.prior_command_custody(workspace, gateway.pid, prior_locator) == progress["priorLocator"]
                        and {str(path.relative_to(client_cache)): digest(path) for path in client_cache.rglob("*") if path.is_file()} == cache_before
                        and {str(path.relative_to(client_catalog)): digest(path) for path in client_catalog.rglob("*") if path.is_file()} == catalog_before):
                    progress["plainReopen"] = "refused-unchanged"
                    windows_partial_progress.write(output / "keyboard-progress.json", progress, progress_binding)
                else:
                    cleanup.append("snapshot-changed")
            except (OSError, ValueError):
                cleanup.append("snapshot-unconfirmed")
        if primary is not None or cleanup:
            diagnostic = windows_diagnostics.receipt(primary, cleanup, owner_code,
                                                     errors[0] if errors else "unavailable")
            (output / "launcher-diagnostic.json").write_text(json.dumps(diagnostic), encoding="utf-8")
        if primary is None and cleanup:
            raise ValueError("owned cleanup failed")
