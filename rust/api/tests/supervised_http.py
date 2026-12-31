"""Exercise retained-parent HTTP continuity without granting ordinary crash reuse."""
import hashlib
import json
import os
from pathlib import Path
import queue
import select
import signal
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading

if not __debug__:
    raise SystemExit("assertions required")
os.umask(0o077)
binary = Path(sys.argv[1]).resolve(strict=True)
root = Path(tempfile.mkdtemp(prefix="supervised-http-")).resolve()
work, services = root / "work", root / "services"
folder = services / "demo"
folder.mkdir(parents=True)
suffix = ".exe" if os.name == "nt" else ""
tool = lambda name: binary / ("lasso-" + name + suffix)
(folder / "service.json").write_text(json.dumps(dict(
    id="demo", name="Demo", executable=str(tool("process-fixture")), args=["sleep"])))
env = {k: os.environ[k] for k in ("SystemRoot", "TEMP", "TMP") if k in os.environ}
env.update(PATH="", SERVICE_LASSO_API_TOKEN=secrets.token_hex(32), LASSO_OBSERVER_TOKEN=secrets.token_hex(32))
locator = work / ".service-lasso/native-instance.json"
pending = locator.with_name("native-instance.pending.json")
args = [tool("gateway"), work, services, tool("process-custodian"), tool("api")]
first, second, third = (secrets.token_bytes(32) for _ in range(3))
children = []
refused = 0


def snapshot():
    return {p.relative_to(root): (p.stat().st_ino, p.stat().st_mode, hashlib.sha256(p.read_bytes()).digest())
            for p in root.rglob("*") if p.is_file()}


def launch(key, old=b""):
    child = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=root,
                             env=dict(env, LASSO_SUPERVISED_HTTP="resume-v1" if old else "start-v1"))
    children.append(child)
    child.stdin.write(key + old)
    child.stdin.flush()
    ready = queue.Queue()
    threading.Thread(target=lambda: ready.put(child.stdout.readline(8192)), daemon=True).start()
    line = ready.get(timeout=15)
    assert key not in line and key.hex().encode() not in line
    event = json.loads(line)
    assert event["event"] == "ready"
    if sys.platform == "linux":
        pid = event["pid"]
        status = Path(f"/proc/{pid}/status").read_text()
        assert f"PPid:\t{child.pid}" in status.splitlines()
        assert Path(f"/proc/{pid}/exe").resolve(strict=True) == tool("api").resolve(strict=True)
        child.worker_fd = os.pidfd_open(pid)
    assert locator.is_file()
    return child


def wait_worker(child):
    if sys.platform == "linux":
        poll = select.poll()
        poll.register(child.worker_fd, select.POLLIN)
        assert poll.poll(10000), "owned policy worker did not exit"
        os.close(child.worker_fd)



def deny(frame, mode="resume-v1", **changes):
    global refused
    before = snapshot()
    profile = {**env, **changes}
    if mode is not None:
        profile["LASSO_SUPERVISED_HTTP"] = mode
    run = subprocess.run(args, env=profile, cwd=root, input=frame, capture_output=True, timeout=10)
    assert run.returncode == 1 and not run.stdout
    assert before == snapshot()
    for value in (first, second, third):
        assert value not in run.stderr and value.hex().encode() not in run.stderr
    refused += 1


passed = False
try:
    subprocess.run([binary / ("state-fixture" + suffix), work, "create"], env=env, check=True,
                   stdout=subprocess.DEVNULL, timeout=10)
    for mode in ("start-v1", "resume-v1"):
        for command in [
            ["--prepare-editor", services, root / "editor", work],
            ["--prepare-broker-workspace", root / "broker"],
            ["--enroll-broker-workspace", work],
        ]:
            before = snapshot()
            trial = subprocess.run([args[0], *command], cwd=root, capture_output=True, input=b"",
                                   timeout=10, env=dict(env, LASSO_SUPERVISED_HTTP=mode))
            assert trial.returncode == 1 and not trial.stdout
            assert b"supervised HTTP requires a dedicated workspace" in trial.stderr
            assert snapshot() == before and not (root / "editor").exists() and not (root / "broker").exists()
            refused += 1
    child = launch(first)
    if sys.platform == "linux":
        before = json.loads((work / ".service-lasso/native-state/state.json").read_bytes())["documents"]["native-worker-guard-v1"]
        signal.pidfd_send_signal(child.worker_fd, signal.SIGKILL)
        wait_worker(child)
        recovered = json.loads(child.stdout.readline(8192))
        assert recovered["event"] == "recovered"
        child.worker_fd = os.pidfd_open(recovered["pid"])
        assert f"PPid:\t{child.pid}" in Path(f"/proc/{recovered['pid']}/status").read_text().splitlines()
        after = json.loads((work / ".service-lasso/native-state/state.json").read_bytes())["documents"]["native-worker-guard-v1"]
        assert after["phase"] == "armed" and after["token"] != before["token"]
    deny(second + first)
    child.kill()
    assert child.wait(timeout=10) != 0
    wait_worker(child)
    saved = locator.read_bytes()
    assert first not in saved and first.hex().encode() not in saved
    # A committed but incomplete worker transition remains evidence and refuses.
    state_path = work / ".service-lasso/native-state/state.json"
    accepted_path = state_path.with_name("accepted.json")
    original_state, original_accepted = state_path.read_bytes(), accepted_path.read_bytes()
    pending_state = json.loads(original_state)
    pending_state["documents"]["native-worker-guard-v1"]["phase"] = "pending"
    pending_bytes = json.dumps(pending_state, separators=(",", ":")).encode()
    state_path.write_bytes(pending_bytes)
    accepted_path.write_bytes(pending_bytes)
    deny(second + first)
    state_path.write_bytes(original_state)
    accepted_path.write_bytes(original_accepted)
    # An unrelated process holding the exact guard cannot authorize continuation.
    state = json.loads(state_path.read_bytes())
    guard = state["documents"]["native-worker-guard-v1"]
    holder = subprocess.Popen([tool("api"), "1"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        env={**env, "LASSO_PRIVATE_GUARD_ROOT": str(work),
             "LASSO_PRIVATE_GUARD_TOKEN": guard["token"], "LASSO_PRIVATE_GUARD_ID": guard["identity"]})
    children.append(holder)
    assert json.loads(holder.stdout.readline(8192))["guard"] == guard["identity"]
    deny(second + first)
    holder.stdin.close()
    assert holder.wait(timeout=10) == 0
    prior = os.environ.get("LASSO_TEST_PRIOR_BIN")
    if prior:
        previous_bin = Path(prior)
        previous_args = [previous_bin / ("lasso-gateway" + suffix), work, services,
                         previous_bin / ("lasso-process-custodian" + suffix), previous_bin / ("lasso-api" + suffix)]
        before = snapshot()
        old = subprocess.run(previous_args, env=env, cwd=root, input=b"", capture_output=True, timeout=10)
        assert old.returncode == 1 and before == snapshot()
    deny(b"", None)
    deny(second, "start-v1")
    deny(second)
    deny(second + third)
    deny(first + first)
    deny(second + first, SERVICE_LASSO_API_TOKEN=secrets.token_hex(32))
    deny(second + first, LASSO_WRITABLE_CATALOG="1")
    deny(second + first, LASSO_NATIVE_BINDING_PIPE="1")
    deny(second + first, LASSO_BROKER_WORKSPACE="1")
    deny(second + first, SERVICE_LASSO_MCP_STDIO="1")
    pending.write_bytes(saved)
    deny(second + first)
    pending.unlink()
    locator.write_bytes(saved + b" ")
    deny(second + first)
    locator.write_bytes(saved)
    foreign = root / "other"
    shutil.copytree(services, foreign)
    args[2] = foreign
    deny(second + first)
    args[2] = services
    child = launch(second, first)
    assert saved != locator.read_bytes()
    child.kill()
    assert child.wait(timeout=10) != 0
    wait_worker(child)
    deny(third + first)
    child = launch(third, second)
    child.stdin.close()
    assert child.wait(timeout=15) == 0 and not locator.exists()
    wait_worker(child)
    deny(first + third)
    if prior:
        old = subprocess.run(previous_args, env=env, cwd=root, input=b"", capture_output=True, timeout=15)
        assert old.returncode == 0 and not locator.exists()
    passed = True
finally:
    for child in children:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)
    if passed:
        shutil.rmtree(root)
    else:
        print("Retained generated HTTP custody trial", root, file=sys.stderr)
print(json.dumps(dict(supervised=True, refusals=refused, rotations=2, clean=True, priorReader=bool(prior))))
