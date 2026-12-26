import argparse
import json
import os
import re
import select
import sys
import time
from urllib.parse import urlparse

from winpty.enums import Backend
from winpty.ptyprocess import PtyProcess


def child_environment(api_url, api_token):
    allowed = ("ComSpec", "PATHEXT", "PATH", "SystemDrive", "SystemRoot", "TEMP", "TMP", "WINDIR")
    environment = {key: os.environ[key] for key in allowed if os.environ.get(key)}
    environment["TERM"] = "xterm-256color"
    parsed = urlparse(api_url)
    if parsed.scheme != "http" or parsed.hostname != "127.0.0.1" or not parsed.port or parsed.username or parsed.password or parsed.path not in ("", "/") or parsed.query or parsed.fragment:
        raise ValueError("invalid local API endpoint")
    if not isinstance(api_token, str) or len(api_token) < 24:
        raise ValueError("invalid API credential")
    environment["SERVICE_LASSO_API_URL"] = api_url
    environment["SERVICE_LASSO_API_TOKEN"] = api_token
    return environment


def terminal_text(text):
    # ConPTY can split a single logical label across styled physical runs.
    text = re.sub(r"\x1b\][^\x07]*?(?:\x07|\x1b\\)", "", text)
    text = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", text)
    return text.replace("\r", "").replace("\n", "")


def wait_for(process, text, expected, timeout_seconds):
    deadline = time.monotonic() + timeout_seconds
    while time.monotonic() < deadline:
        visible = terminal_text(text)
        if all(value in visible for value in expected):
            return True, text
        readable, _, _ = select.select([process], [], [], min(0.1, max(0, deadline - time.monotonic())))
        if readable:
            try:
                text += process.read()
            except EOFError:
                break
    visible = terminal_text(text)
    return all(value in visible for value in expected), text


def emit(result):
    print(json.dumps(result, separators=(",", ":")))


def fail(stage):
    emit({"ok": False, "stage": stage})
    return 1


def close_owned_process(process):
    try:
        process.close(force=True)
        return not process.isalive()
    except Exception:
        return False


def main():
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--executable", required=True)
    parser.add_argument("--mode", choices=("unavailable", "connected"), required=True)
    parser.add_argument("--stable-ga", action="store_true")
    args = parser.parse_args()
    api_url = os.environ.get("SERVICE_LASSO_API_URL")
    api_token = os.environ.get("SERVICE_LASSO_API_TOKEN")

    for rust in ([False, True] if args.stable_ga else [False]):
        if run_case(args, api_url, api_token, rust):
            return 1
    if args.mode == "unavailable":
        emit({"ok": True, "mode": "unavailable", "startup": "unavailable", "navigation": "not_applicable", "exit": "q"})
    else:
        emit({"ok": True, "mode": "connected", "startup": "connected", "navigation": "help", "exit": "q"})
    return 0


def run_case(args, api_url, api_token, rust):
    stage = "setup"
    primary_stage = None
    process = None
    cleanup_failed = False
    try:
        stage = "launch"
        env = child_environment(api_url, api_token)
        if rust:
            env["SERVICE_LASSO_TUI_CLIENT"] = "rust"
        process = PtyProcess.spawn([args.executable], cwd=os.path.dirname(args.executable), env=env, dimensions=(40, 120), backend=Backend.ConPTY)
        text = ""
        stage = "startup"
        if args.stable_ga:
            startup_expected = ("1 Stack", "2 Dashboard", "3 Graph") if rust else ("Service Lasso", "Stack")
            if args.mode == "connected":
                startup_expected += ("Bundle proof", "bundle-proof", "Current" if rust else "live")
            else:
                startup_expected += ("Core inventory unavailable", "F5 retry") if rust else ("runtime connection failed",)
        else:
            expected = "Runtime identity:" if args.mode == "connected" else "Runtime API unavailable"
            startup_expected = ("Service Lasso TUI", expected)
        startup_ok, text = wait_for(process, text, startup_expected, 20)
        if not startup_ok:
            primary_stage = stage
        if args.mode == "connected" and "Runtime API unavailable" in terminal_text(text):
            primary_stage = stage
        if primary_stage is None and args.mode == "connected":
            stage = "navigation"
            if not args.stable_ga:
                process.write("d")
                time.sleep(0.3)
            # Capture the help text only after the initial frame.
            text = ""
            process.write("?")
            navigation_expected = ("Keyboard help", "Esc / ?") if args.stable_ga else ("d dashboard", "esc back")
            if rust:
                navigation_expected = ("Navigation", "inspect", "Esc Close")
            navigation_ok, text = wait_for(process, text, navigation_expected, 10)
            if not navigation_ok:
                primary_stage = stage
        if primary_stage is None:
            stage = "exit"
            if args.stable_ga and args.mode == "connected":
                process.write("\x1b")
                time.sleep(0.3)
            process.write("q")
            deadline = time.monotonic() + 5
            while process.isalive() and time.monotonic() < deadline:
                try:
                    readable, _, _ = select.select([process], [], [], 0.1)
                    if readable:
                        text += process.read()
                except EOFError:
                    break
            if process.isalive():
                primary_stage = stage
    except Exception:
        primary_stage = stage
    finally:
        if process is not None:
            cleanup_failed = not close_owned_process(process)
    if cleanup_failed:
        emit({"ok": False, "stage": "cleanup", "primaryStage": primary_stage or "none"})
        return 1
    if primary_stage is not None:
        return fail("rust-" + primary_stage if rust else primary_stage)
    return 0


if __name__ == "__main__":
    sys.exit(main())
