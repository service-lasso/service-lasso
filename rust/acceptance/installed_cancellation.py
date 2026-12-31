"""Installed Linux cancellation through the actual Rust launcher and keyboard."""
import json
import os
import pwd
from contextlib import contextmanager
import stat
from pathlib import Path
import secrets
import select
import subprocess
import sys
import tempfile
import time

# Standalone entry uses the same isolated source-import boundary as the controller.
if __name__ == "__main__":
    if not sys.flags.isolated or not sys.dont_write_bytecode:
        raise SystemExit("invoke with python3 -I -B")
    _cache = tempfile.TemporaryDirectory(prefix="installed-cancellation-pycache-")
    sys.pycache_prefix = _cache.name
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    for _key in list(os.environ):
        if _key.startswith("GIT_") or _key in ("PYTHONPATH", "PYTHONHOME"):
            del os.environ[_key]
    os.environ["PYTHONPYCACHEPREFIX"] = _cache.name

from installed_recovery import Custody, children
from installed_reload import keyboard
from installed_rust import LIMIT, decode, digest, read, ready, require, same, verify
from installed_suite import stage


def cases():
    for kind in ("action", "setup"):
        for columns, rows in ((80, 24), (120, 36)):
            for lost in (False, True):
                yield dict(kind=kind, status="cancelled", lostReply=lost, executePosts=1,
                           cancelPosts=1, declinedReviewNoPost=True, sameRootRead=True,
                           liveProcessHandlesDrained=2, noRepeatedCancellation=True,
                           nativeKeyboard=True, terminalRestored=True, columns=columns, rows=rows)


def sources(root, repo, revision):
    require(repo.is_absolute() and len(revision) == 40, "test checkout")
    for name in ("cancellation_core.py", "service_mutations.py", "pty_screen.py", "fixtures/cancellable.rs"):
        data = subprocess.run(["git", "--no-replace-objects", "-C", repo, "cat-file", "blob",
                               f"{revision}:rust/tests/{name}"], check=True,
                              capture_output=True, timeout=15).stdout
        require(0 < len(data) < 262144, "terminal source")
        (root / Path(name).name).write_bytes(data)
    fixture = root / "cancellable"
    subprocess.run(["rustc", "--edition=2024", "cancellable.rs", "-o", fixture],
                   cwd=root, check=True, timeout=90, capture_output=True)
    return fixture


def observe_tree(gateway, worker, hashes, custody):
    # Observe the original tree directly. The keyboard driver has independent
    # handles, but may exit before it can report that the helpers stopped.
    until = time.monotonic() + 25
    while time.monotonic() < until:
        parents = children(gateway) - {worker}
        if parents:
            parent, = parents
            commands = children(parent)
            if commands:
                command, = commands
                leaves = children(command)
                if leaves:
                    leaf, = leaves
                    custody.hold(parent, "custodian", hashes["lasso-process-custodian"])
                    custody.hold(command, "command", hashes["fixture"])
                    custody.hold(leaf, "leaf", hashes["fixture"])
                    require(parent in children(gateway) and command in children(parent)
                            and leaf in children(command), "changed command ancestry")
                    return
        time.sleep(.01)
    raise ValueError("unobserved command tree")


class DriverInterrupted(Exception):
    """Negative control only. Never interchangeable with a trial receipt."""


def trial(root, home, tui, hashes, fixture, expected, custody, *, interrupt=False):
    home.mkdir(mode=0o700)
    work = home / "workspace"
    kind = expected["kind"]
    name = "demo" if kind == "action" else "setup"
    folder = home / "services" / name
    folder.mkdir(parents=True)
    manifest = dict(id=name, name=name, executable=str(fixture))
    pin = hashes["fixture"]
    if kind == "action":
        manifest["actions"] = dict(hold=dict(mode="command", nativeSubcommandsSha256=pin,
                                             requiresConfirmation=True, args=["hold"], timeoutSeconds=60))
    else:
        step = dict(executable=str(fixture), args=["hold"], outputs=["data/held.json"], rerun="always")
        manifest["setup"] = dict(nativeSubcommandsSha256=pin, steps=dict(hold=step))
    (folder / "service.json").write_text(json.dumps(manifest))
    env = dict(PATH="", HOME=str(home), TMPDIR=str(home))
    admin = secrets.token_hex(32)
    owner = subprocess.Popen(
        [root / "bin/service-lasso", "serve", "--noautostart", "--services-root",
         folder.parent, "--workspace-root", work], cwd=home, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env=dict(env, SERVICE_LASSO_API_TOKEN=admin, LASSO_OBSERVER_TOKEN=secrets.token_hex(32),
                 LASSO_MCP_READ_TOKEN=secrets.token_hex(32)))
    try:
        api, _, first = ready(owner)
        custody.hold(owner.pid, "launcher", hashes["service-lasso"])
        gateway, = children(owner.pid)
        custody.hold(gateway, "gateway", hashes["lasso-gateway"])
        worker = first["pid"]
        require(worker in children(gateway), "worker ancestry")
        custody.hold(worker, "worker", hashes["lasso-api"])
        def observe():
            observe_tree(gateway, worker, hashes, custody)
            if interrupt:
                require(not select.select(list(custody.handles.values()), [], [], 0)[0],
                        "workload already exited")
                raise DriverInterrupted()

        result = keyboard(
            [sys.executable, "-E", "-B", "-s", root / "cancellation_core.py", tui],
            home=home, custody=custody, image=hashes["tui"],
            observe=observe,
            env=dict(env, SELECTED_TEST_ORIGIN=api, SELECTED_TEST_ADMIN_TOKEN=admin,
                     SELECTED_TEST_SERVICE=name, SELECTED_TEST_MODE=kind, SELECTED_TEST_NAME="hold",
                     SELECTED_TEST_COLUMNS=str(expected["columns"]), SELECTED_TEST_ROWS=str(expected["rows"]),
                     CANCEL_TEST_WORKSPACE=str(work), CANCEL_TEST_EXECUTABLE=str(fixture),
                     CANCEL_TEST_LOST_REPLY=str(int(expected["lostReply"]))))
        require(result.returncode == 0 and not result.stderr and len(result.stdout) < 4096,
                "cancellation driver")
        actual = decode(result.stdout)
        require(same(actual, expected), "cancellation response")
        require(owner.poll() is None and gateway in children(owner.pid) and
                worker in children(gateway), "owner changed")
    finally:
        try:
            owner.stdin.close()
            require(owner.wait(timeout=25) == 0, "launcher shutdown")
        except subprocess.TimeoutExpired:
            owner.kill()
            owner.wait(timeout=10)
            raise
        finally:
            owner.stdout.close()
    return actual


@contextmanager
def private_scratch(value):
    scratch = Path(value)
    base = Path(pwd.getpwuid(os.getuid()).pw_dir) / "scratch"
    require(scratch.is_absolute() and scratch != base and ".." not in scratch.parts,
            "scratch root required")
    try:
        scratch.relative_to(base)
    except ValueError:
        raise ValueError("scratch boundary required") from None
    held = []
    current = Path(scratch.anchor)
    try:
        fd = os.open(current, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        held.append((current, fd, os.fstat(fd)))
        for part in scratch.parts[1:]:
            fd = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=fd)
            current /= part
            held.append((current, fd, os.fstat(fd)))
        info = held[-1][2]
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) & 0o077 == 0,
                "private scratch root required")
        yield scratch
        for path, handle, original in held:
            named = path.lstat(); current_info = os.fstat(handle)
            require(not stat.S_ISLNK(named.st_mode) and
                    (named.st_dev, named.st_ino) == (original.st_dev, original.st_ino) ==
                    (current_info.st_dev, current_info.st_ino), "scratch identity changed")
    finally:
        for _, handle, _ in reversed(held):
            os.close(handle)


def run(pins, repo):
    require(sys.flags.optimize == 0, "assertions required")
    with private_scratch(os.environ.get("SERVICE_LASSO_TEST_SCRATCH", "")) as scratch:
        return run_in_scratch(pins, repo, scratch)


def run_in_scratch(pins, repo, scratch):
    root = Path(tempfile.mkdtemp(prefix="installed-cancel-", dir=scratch))
    try:
        tui = stage(pins["tui"], root)
        pair = pins["releases"]["current"]
        payload = verify(pair)
        installed = root / "bin"
        installed.mkdir(mode=0o700)
        for name, data in payload.items():
            path = installed / name
            with path.open("xb") as stream:
                stream.write(data)
            path.chmod(0o400 if name.endswith(".json") else 0o500)
        fixture = sources(root, repo, pins["tui"]["revision"])
        hashes = {name: digest(data) for name, data in payload.items()}
        hashes.update(tui=tui["sha256"], fixture=digest(read(fixture, LIMIT)))
        # Interrupt the keyboard driver with both helpers still alive. Accept
        # only the injected failure, after real launcher EOF and all seven exits.
        with Custody() as custody:
            try:
                trial(root, root / "interrupted", Path(tui["path"]), hashes,
                      fixture, next(cases()), custody, interrupt=True)
            except DriverInterrupted:
                require(set(custody.handles) == {"launcher", "gateway", "worker", "terminal",
                                                 "custodian", "command", "leaf"}, "missing process")
            else:
                raise ValueError("driver interruption not exercised")
        results = []
        for index, expected in enumerate(cases()):
            with Custody() as custody:
                results.append(trial(root, root / str(index), Path(tui["path"]), hashes,
                                     fixture, expected, custody))
            require(all(read(installed / k, LIMIT) == v for k, v in payload.items())
                    and digest(read(Path(tui["path"]), LIMIT)) == hashes["tui"]
                    and digest(read(fixture, LIMIT)) == hashes["fixture"], "changed installed image")
    except BaseException:
        print("Retained private cancellation trial", root, file=sys.stderr)
        raise
    # Keep generated evidence; do not recursively delete a pathname that could
    # have been replaced after the original test processes exited.
    return dict(qualified=False, scope="linux-x64-installed-cancellation", runs=results,
                interruptedDriverExits=7,
                coreArchive=pair["core"]["sha256"], cliArchive=pair["cli"]["sha256"],
                tuiArchive=pins["tui"]["sha256"])


if __name__ == "__main__":
    from installed_controller import source_identity
    require(len(sys.argv) == 4, "trusted pins, TUI repository and test source revision required")
    source_identity(sys.argv[3])
    result = run(decode(read(Path(sys.argv[1]), 65536)), Path(sys.argv[2]))
    source_identity(sys.argv[3])
    print(json.dumps(result))
