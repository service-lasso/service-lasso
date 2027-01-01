"""Bounded PTY observation helpers for the proposed SI-10 fixture.

Preparation only; do not execute until the complete fixture is reviewed.
"""
import errno
import fcntl
import hashlib
import os
import pty
import select
import signal
import struct
import subprocess
import termios
import time
from pathlib import Path

from pty_screen import rendered_screen
from network import drop_exec_privileges


def actual_image(pid):
    with open(f'/proc/{pid}/exe', 'rb') as image:
        return hashlib.file_digest(image, 'sha256').hexdigest()


def child_still_bound(parent, child, held_pid, held_child, expected_launcher,
                      expected_tui, children, same_context):
    return (held_pid == child and not select.select([held_child], [], [], 0)[0] and
            children(parent) == {child} and not children(child) and
            actual_image(parent) == expected_launcher and actual_image(child) == expected_tui and
            same_context(parent) and same_context(child))


def drain_and_redraw(master, held_child, deadline):
    discarded_total = 0
    while select.select([master], [], [], 0)[0]:
        discarded = os.read(master, 65536)
        if not discarded:
            raise ValueError('terminal_closed_early')
        discarded_total += len(discarded)
        if discarded_total > 8_000_000 or time.monotonic() >= deadline:
            raise ValueError('terminal_limit')
    signal.pidfd_send_signal(held_child, signal.SIGWINCH)


def show_service(launcher, home, env, api, expected_launcher, expected_tui, children, same_context):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 36, 120, 0, 0))
    original = termios.tcgetattr(slave)
    process = None
    held_child = None
    held_pid = None
    frame = bytearray()
    try:
        process = subprocess.Popen([str(launcher), 'tui', '--api', api, '--no-mouse'],
                                   cwd=home, env=env, stdin=slave, stdout=slave,
                                   stderr=slave, start_new_session=True,
                                   preexec_fn=drop_exec_privileges)
        deadline = time.monotonic() + 30
        bound = False
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise ValueError('terminal_exited_early')
            if select.select([master], [], [], .1)[0]:
                block = os.read(master, 65536)
                if not block:
                    raise ValueError('terminal_closed_early')
                frame.extend(block)
                if len(frame) > 8_000_000:
                    raise ValueError('terminal_limit')
            owned = children(process.pid)
            if len(owned) == 1:
                child = next(iter(owned))
                try:
                    bound = (actual_image(process.pid) == expected_launcher and
                             actual_image(child) == expected_tui and
                             children(process.pid) == {child} and
                             same_context(process.pid) and same_context(child))
                except FileNotFoundError:
                    bound = False
            if bound and held_child is None:
                held_child = os.pidfd_open(child)
                held_pid = child
                # Revalidate first, then discard pending pre-custody bytes and
                # request a fresh redraw from the held child.
                if not child_still_bound(process.pid, child, held_pid, held_child,
                                         expected_launcher, expected_tui, children, same_context):
                    raise ValueError('terminal_child_changed')
                drain_and_redraw(master, held_child, deadline)
                frame.clear()
            if bound:
                if not child_still_bound(process.pid, child, held_pid, held_child,
                                         expected_launcher, expected_tui, children, same_context):
                    raise ValueError('terminal_child_changed')
            screen = '\n'.join(rendered_screen(frame, 120, 36))
            if bound and 'demo' in screen and 'Current' in screen:
                break
        else:
            raise ValueError('terminal_unavailable')
        os.write(master, b'\x03')
        if process.wait(timeout=10) != 0:
            raise ValueError('terminal_exit')
        while select.select([master], [], [], .1)[0]:
            try:
                block = os.read(master, 65536)
            except OSError as error:
                if error.errno == errno.EIO:
                    break
                raise
            if not block:
                break
            frame.extend(block)
            if len(frame) > 8_000_000:
                raise ValueError('terminal_limit')
        if held_child is None or not select.select([held_child], [], [], 10)[0]:
            raise ValueError('terminal_child_not_exited')
        if termios.tcgetattr(slave) != original or b'\x1b[?1049l' not in frame:
            raise ValueError('terminal_not_restored')
    finally:
        if process is not None and process.poll() is None:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=10)
        if held_child is not None:
            try:
                if not select.select([held_child], [], [], 0)[0]:
                    signal.pidfd_send_signal(held_child, signal.SIGKILL)
                    select.select([held_child], [], [], 10)
            finally:
                os.close(held_child)
        os.close(master)
        os.close(slave)
