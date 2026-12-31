"""Isolated generated-gateway supervisor; no product continuation authority."""
import ctypes
import fcntl
import hmac
import hashlib
import stat
import os
import select
import signal
import socket
import subprocess
import sys
import time

CLEANUP_REPORTED = False


def fail():
    raise RuntimeError("fixture custody unavailable")


def read_exact(stream, count):
    data = b""
    while len(data) < count:
        part = stream.recv(count - len(data))
        if not part:
            fail()
        data += part
    return data


def require_quiet(stream):
    timeout = stream.gettimeout()
    try:
        stream.setblocking(False)
        try:
            stream.recv(1, socket.MSG_PEEK)
        except BlockingIOError:
            return
        fail()
    finally:
        stream.settimeout(timeout)


def read_fd(fd, count, deadline, line=False):
    data = b""
    while len(data) < count:
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([fd], [], [], left)[0]:
            fail()
        part = os.read(fd, 1 if line else count - len(data))
        if not part:
            fail()
        data += part
        if line and data.endswith(b"\n"):
            return data
    if line:
        fail()
    return data


def require_no_children():
    try:
        os.waitpid(-1, os.WNOHANG)
    except ChildProcessError:
        return
    fail()


def wait_adopted(deadline, wake):
    reaped = 0
    while True:
        try:
            pid, _status = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return reaped
        if pid:
            reaped += 1
            continue
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([wake], [], [], left)[0]:
            fail()
        try:
            while os.read(wake, 4096):
                pass
        except BlockingIOError:
            pass


def main():
    global CLEANUP_REPORTED
    if sys.platform != "linux" or len(sys.argv) != 8 or sys.argv[1] not in ("crash", "resume"):
        fail()
    mode = sys.argv[1]
    control_fd = fcntl.fcntl(3, fcntl.F_DUPFD_CLOEXEC, 10)
    os.close(3)
    reserved = os.open("/dev/null", os.O_RDONLY | os.O_CLOEXEC)
    if reserved != 3:
        os.close(reserved)
        fail()
    controller = socket.socket(fileno=control_fd)
    controller.settimeout(20)
    token = read_exact(controller, 32)
    if token == bytes(32):
        fail()
    if ctypes.CDLL(None, use_errno=True).prctl(36, 1, 0, 0, 0) != 0:
        fail()
    require_no_children()
    expected = sys.argv[3]
    if len(expected) != 64 or any(c not in "0123456789abcdef" for c in expected):
        fail()
    source = os.open(sys.argv[2], os.O_RDONLY | os.O_CLOEXEC | os.O_NOFOLLOW)
    image = os.memfd_create("queue-phase-image", os.MFD_CLOEXEC | os.MFD_ALLOW_SEALING)
    try:
        metadata = os.fstat(source)
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_size <= 0 or metadata.st_size > 256 * 1024 * 1024:
            fail()
        digest = hashlib.sha256()
        total = 0
        while True:
            block = os.read(source, 1024 * 1024)
            if not block:
                break
            total += len(block)
            if total > metadata.st_size:
                fail()
            digest.update(block)
            view = memoryview(block)
            while view:
                written = os.write(image, view)
                if written <= 0:
                    fail()
                view = view[written:]
        if total != metadata.st_size or not hmac.compare_digest(digest.hexdigest(), expected):
            fail()
        seals = fcntl.F_SEAL_SEAL | fcntl.F_SEAL_SHRINK | fcntl.F_SEAL_GROW | fcntl.F_SEAL_WRITE
        fcntl.fcntl(image, fcntl.F_ADD_SEALS, seals)
        if fcntl.fcntl(image, fcntl.F_GET_SEALS) & seals != seals:
            fail()
    except BaseException:
        os.close(image)
        raise
    finally:
        os.close(source)
    wake_read, wake_write = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC)
    old_handler = signal.signal(signal.SIGCHLD, lambda *_: None)
    old_wakeup = signal.set_wakeup_fd(wake_write)
    if old_wakeup != -1:
        fail()
    parent_sock, child_sock = socket.socketpair()
    gateway_fd = fcntl.fcntl(child_sock.fileno(), fcntl.F_DUPFD_CLOEXEC, 10)
    child_sock.close()
    os.dup2(gateway_fd, 3, inheritable=True)
    os.close(gateway_fd)
    gateway = None
    held_root = None
    verified = False
    try:
        gateway = subprocess.Popen([f"/proc/self/fd/{image}", *sys.argv[4:]], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   stderr=subprocess.DEVNULL, pass_fds=((3, image) if mode == "crash" else (image,)), close_fds=True,
                                   preexec_fn=lambda: fcntl.fcntl(image, fcntl.F_SETFD, fcntl.FD_CLOEXEC))
        os.close(3)
        os.close(image)
        held_root = os.pidfd_open(gateway.pid)
        parent_sock.settimeout(20)
        if mode == "crash":
            parent_sock.sendall(token)
        key = read_fd(0, 32 if mode == "crash" else 64, time.monotonic() + 20)
        gateway.stdin.write(key)
        gateway.stdin.flush()
        ready = read_fd(gateway.stdout.fileno(), 65536, time.monotonic() + 20, line=True)
        sys.stdout.buffer.write(ready)
        sys.stdout.buffer.flush()
        if mode == "crash":
            if not hmac.compare_digest(read_exact(parent_sock, 32), token):
                fail()
            require_quiet(parent_sock)
            controller.sendall(b"P" + token)
            if not hmac.compare_digest(read_exact(controller, 33), b"K" + token) or gateway.poll() is not None:
                fail()
            require_quiet(parent_sock)
            require_quiet(controller)
            signal.pidfd_send_signal(held_root, signal.SIGKILL)
            if gateway.wait(timeout=20) != -signal.SIGKILL:
                fail()
        else:
            controller.sendall(b"R" + token)
            if not hmac.compare_digest(read_exact(controller, 33), b"X" + token) or gateway.poll() is not None:
                fail()
            require_quiet(controller)
            gateway.stdin.close()
            if gateway.wait(timeout=20) != 0:
                fail()
        parent_sock.close()
        gateway.stdin.close()
        gateway.stdout.close()
        adopted = wait_adopted(time.monotonic() + 20, wake_read)
        if mode == "crash" and adopted == 0:
            fail()
        verified = True
    finally:
        cleanup = "verified" if verified else "uncertain"
        if gateway is not None and not verified:
            try:
                if held_root is None:
                    fail()
                if gateway.poll() is None:
                    signal.pidfd_send_signal(held_root, signal.SIGKILL)
                    gateway.wait(timeout=20)
                wait_adopted(time.monotonic() + 20, wake_read)
                cleanup = "verified"
            except BaseException:
                cleanup = "uncertain"
        elif gateway is None:
            try:
                require_no_children()
                cleanup = "verified"
            except BaseException:
                cleanup = "uncertain"
        try:
            if gateway is None:
                os.close(3)
                os.close(image)
            else:
                gateway.stdin.close()
                gateway.stdout.close()
            if held_root is not None:
                os.close(held_root)
            signal.set_wakeup_fd(-1)
            signal.signal(signal.SIGCHLD, old_handler)
            os.close(wake_read)
            os.close(wake_write)
            parent_sock.close()
        except BaseException:
            cleanup = "uncertain"
            verified = False
        try:
            if verified and cleanup == "verified":
                controller.sendall(b"D" + token)
        finally:
            controller.close()
        if not verified:
            print("fixtureCleanup=" + cleanup, file=sys.stderr)
            CLEANUP_REPORTED = True
    if not verified:
        fail()


if __name__ == "__main__":
    try:
        main()
    except BaseException:
        if not CLEANUP_REPORTED:
            print("fixtureCleanup=uncertain", file=sys.stderr)
        print("fixture custody unavailable", file=sys.stderr)
        sys.exit(1)
