"""Optional pinned Linux catalog keyboard child; original controller owns lifecycle."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import time
import terminal_ui_custody
import subprocess

SOURCE = "ca4e58ba50fc448d81941c22ea3746a8b9366848"
FILES = {"catalog_terminal.py": "3033ff2bcb64e371d0e4e240880a5361168d602f43951cc523ddfbc9116c9003",
         "native_terminal_custody.py": "aa46b0ac43ea2053b4fa2d66e95b280b81e1f98465dc5744935eada235e4c974",
         "terminal.py": "84e975a697e5c767f36637063662fc5c9136b507a6dc08e55ad5781fc7d14b39"}
TUI_SOURCE = "07e75052543adc6c50afa51e7dff56582d7265d9"
TUI_SHA = "dc343883a1b8a7c260f5cc0a99ce54b247197e6e60d0965162bfaf57600dcb9b"


def require(value):
    if not value:
        raise ValueError("catalog keyboard custody refused")


def digest(path):
    with Path(path).open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def pins(bundle, binary):
    require(bundle.is_absolute() and binary.is_absolute() and not bundle.is_symlink() and not binary.is_symlink())
    for name, expected in FILES.items():
        file = bundle / name
        require(file.is_file() and not file.is_symlink() and file.stat().st_size < 1024 * 1024 and digest(file) == expected)
    require(digest(binary) == TUI_SHA)


class OwnedChildFailure(RuntimeError):
    def __init__(self, reason, captured, drained, known_drained=False, capture_uncertain=False):
        super().__init__("owned catalog child failed")
        self.reason, self.captured, self.drained = reason, captured, drained
        self.known_drained, self.capture_uncertain = known_drained, capture_uncertain


def owned_child(command, env, binary, *, timeout=180, on_capture=None):
    # Only this qualification process becomes a subreaper. No product setting changes.
    library = ctypes.CDLL(None, use_errno=True)
    require(library.prctl(36, 1, 0, 0, 0) == 0)  # PR_SET_CHILD_SUBREAPER
    custody = terminal_ui_custody.Custody({"python": Path("/usr/bin/python3"), "tui": binary})
    own = custody.root(os.getpid())
    def capture():
        for _ in range(32):
            try:
                terminal_ui_custody.Custody.capture(custody)
                return
            except (terminal_ui_custody.OwnedExited, ProcessLookupError):
                continue
        raise ValueError("owned child roster unavailable")
    child = None
    failure = None
    captured = 0
    handlers = {kind: signal.getsignal(kind) for kind in (signal.SIGTERM, signal.SIGINT)}
    def interrupt(_kind, _frame):
        raise InterruptedError("catalog child interrupted")
    for kind in handlers:
        signal.signal(kind, interrupt)
    try:
        startup_mask = signal.pthread_sigmask(signal.SIG_BLOCK, set(handlers))
        try:
            child = subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                     preexec_fn=lambda: signal.pthread_sigmask(signal.SIG_SETMASK, startup_mask))
            custody.held[child.pid] = terminal_ui_custody.Held(child.pid, custody.images, own.pid)
        finally:
            signal.pthread_sigmask(signal.SIG_SETMASK, startup_mask)
        until = time.monotonic() + timeout
        while child.poll() is None:
            try:
                capture()
            except (terminal_ui_custody.OwnedExited, ProcessLookupError):
                pass  # A short --version child may already have exited; never signal by number.
            captured = max(captured, sum(pid not in (own.pid, child.pid) for pid in custody.held))
            if on_capture is not None:
                on_capture(captured)
            if time.monotonic() >= until:
                raise subprocess.TimeoutExpired(command, timeout)
            time.sleep(.01)
        capture()
        require(all(pid == own.pid or held.exited() for pid, held in custody.held.items()))
        stdout, stderr = child.communicate(timeout=2)
        require(len(stdout) <= 32768 and len(stderr) <= 32768)
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, command)
        return stdout
    except BaseException as error:
        failure = error
        raise
    finally:
        # An outer TERM/INT cannot cut across the bounded cleanup interval.
        mask = signal.pthread_sigmask(signal.SIG_BLOCK, set(handlers))
        known_drained = False
        capture_uncertain = False
        def recapture():
            nonlocal capture_uncertain
            try:
                capture()
            except BaseException:
                capture_uncertain = True
        def kill_known():
            nonlocal capture_uncertain
            for pid, held in reversed(list(custody.held.items())):
                if pid != own.pid:
                    try:
                        held.kill()
                    except BaseException:
                        capture_uncertain = True
        def known_exited():
            nonlocal capture_uncertain
            for pid, held in custody.held.items():
                if pid != own.pid:
                    try:
                        if not held.exited():
                            return False
                    except BaseException:
                        capture_uncertain = True
                        return False
            return True
        try:
            if child is not None and failure is not None:
                root = custody.held.get(child.pid)
                try:
                    if root is not None and not root.exited():
                        frozen = False
                        try:
                            signal.pidfd_send_signal(root.fd, signal.SIGSTOP)
                            end = time.monotonic() + 1
                            while time.monotonic() < end and not root.exited():
                                root.valid()
                                if (root.directory / "stat").read_text().rsplit(")", 1)[1].split()[0] in ("T", "t"):
                                    frozen = True
                                    break
                                time.sleep(.005)
                        except (terminal_ui_custody.OwnedExited, ProcessLookupError, FileNotFoundError):
                            require(root.exited(100))
                        if not frozen and not root.exited():
                            root.kill()
                except BaseException:
                    capture_uncertain = True
                # Capture failure cannot skip signalling the original held roster.
                recapture()
                kill_known()
                try:
                    child.wait(timeout=5)
                except BaseException:
                    capture_uncertain = True
                end = time.monotonic() + 5
                while time.monotonic() < end:
                    recapture()
                    kill_known()
                    if known_exited():
                        known_drained = True
                        break
                    time.sleep(.01)
                for pid, held in custody.held.items():
                    if pid != own.pid and held.exited():
                        try:
                            os.waitid(os.P_PIDFD, held.fd, os.WEXITED | os.WNOHANG)
                        except ChildProcessError:
                            pass
                error = OwnedChildFailure(type(failure).__name__,
                    max(captured, sum(pid not in (own.pid, child.pid) for pid in custody.held)),
                    known_drained and not capture_uncertain, known_drained, capture_uncertain)
                if not known_drained:
                    error.retained_custody = custody
                raise error from None
        finally:
            if child is not None:
                for stream in (child.stdout, child.stderr):
                    stream.close()
            if failure is None or known_drained:
                custody.close()
            else:
                # Never close a known-live handle and call it drained.
                for pid, held in custody.held.items():
                    if pid == own.pid or held.exited():
                        held.close()
            for kind, handler in handlers.items():
                signal.signal(kind, handler)
            signal.pthread_sigmask(signal.SIG_SETMASK, mask)


def run(args):
    bundle, binary, scratch = Path(args.bundle), Path(args.binary), Path(args.scratch)
    pins(bundle, binary)
    require(digest(Path(__file__).with_name("terminal_ui_custody.py")) == "5188f1f64da81cd7debfb1fee7bef5e025e3fea47103ea32c528ab863921c636")
    require(not scratch.exists() and args.pid > 1)
    scratch.mkdir(mode=0o700)
    (scratch / "generated-catalog-ui").write_bytes(b"generated-catalog-ui-v1\n")
    pidfd = os.pidfd_open(args.pid)
    try:
        with open(f"/proc/{args.pid}/exe", "rb") as image:
            initial = os.fstat(image.fileno())
            image_sha = hashlib.file_digest(image, "sha256").hexdigest()
            require(not select.select([pidfd], [], [], 0)[0])
            result = scratch / "result.json"
            env = dict(PATH="", TERMINAL_UI_TEST_ORIGIN=os.environ["TERMINAL_UI_TEST_ORIGIN"],
                       TERMINAL_UI_TEST_ADMIN_TOKEN=os.environ["TERMINAL_UI_TEST_ADMIN_TOKEN"],
                       TERMINAL_UI_TEST_SERVICE="echo-tui", TERMINAL_UI_TEST_SCRATCH=str(scratch))
            owned_child(["/usr/bin/python3", "-B", bundle / "catalog_terminal.py", "--binary", binary,
                            "--sha256", TUI_SHA, "--revision", TUI_SOURCE, "--result", result],
                           env, binary)
            require(not select.select([pidfd], [], [], 0)[0])
            current = os.stat(f"/proc/{args.pid}/exe")
            require((initial.st_dev, initial.st_ino) == (current.st_dev, current.st_ino))
            image.seek(0)
            require(hashlib.file_digest(image, "sha256").hexdigest() == image_sha)
        pins(bundle, binary)
        require(result.is_file() and not result.is_symlink() and result.stat().st_size <= 16384)
        receipt = json.loads(result.read_bytes())
        require(receipt["scope"] == "generated-linux-catalog-echo-terminal-ui" and receipt["tuiSource"] == TUI_SOURCE and receipt["tuiSha256"] == TUI_SHA)
        for name in ["qualified", "inputEffectVerified", "serviceProcessIdentityVerifiedByChild", "coreCustodyVerifiedByChild", "otherHostsVerified", "sshVerified"]:
            require(receipt[name] is False)
        require(len(receipt["cases"]) == 2)
        for case, geometry in zip(receipt["cases"], [(80, 24), (120, 36)]):
            require((case["cols"], case["rows"]) == geometry)
            for name in ["nativeEchoCells", "readOnly", "explicitEnable", "coreGeometryReadback", "disabled", "sameAvailableSessionAfterDetach", "ownTuiExited", "terminalRestored"]:
                require(case[name] is True)
        return {"qualified": False, "driverSource": SOURCE, "driverFiles": FILES, "sameNativePidfdStayedLive": True,
                "heldNativeImageSha256": image_sha, "keyboard": receipt}
    finally:
        os.close(pidfd)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ["bundle", "binary", "scratch"]:
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--pid", type=int, required=True)
    print(json.dumps(run(parser.parse_args())))
