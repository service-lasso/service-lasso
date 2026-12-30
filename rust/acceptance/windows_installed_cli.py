"""Installed launcher/CLI identity and authenticated loopback request proof."""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import threading
import time
from urllib.parse import urlsplit

from windows_owned_job import OwnedJob
from windows_process_handles import Held, child, parents


def exercise(home, launcher, launcher_sha, cli, cli_sha, api, env, credential, *, denied):
    origin = urlsplit(api)
    if origin.scheme != "http" or origin.hostname != "127.0.0.1" or not origin.port:
        raise ValueError("loopback origin")
    requested, release = threading.Event(), threading.Event()
    class Relay(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass
        def do_GET(self):
            requested.set()
            if not release.wait(15) or not self.path.startswith("/api/"):
                self.send_error(502)
                return
            if self.headers.get("Authorization") != "Bearer " + credential or self.headers.get("x-service-lasso-admin-token"):
                self.send_error(502)
                return
            conn = http.client.HTTPConnection("127.0.0.1", origin.port, timeout=15)
            try:
                headers = {k: self.headers[k] for k in ("Authorization", "x-service-lasso-admin-token")
                           if self.headers.get(k)}
                conn.request("GET", self.path, headers=headers)
                response = conn.getresponse(); body = response.read(1048577)
                if len(body) > 1048576 or credential.encode() in body:
                    raise ValueError("CLI relay body")
                self.send_response(response.status)
                self.send_header("Content-Type", response.getheader("Content-Type", "application/json"))
                self.send_header("Content-Length", str(len(body)))
                self.end_headers(); self.wfile.write(body)
            finally:
                conn.close()
    relay = ThreadingHTTPServer(("127.0.0.1", 0), Relay)
    relay.daemon_threads = True
    thread = threading.Thread(target=relay.serve_forever, daemon=True); thread.start()
    root = proc = image = None
    job = None
    try:
        args = [str(launcher), "cli", "--core-url", f"http://127.0.0.1:{relay.server_port}",
                "service", "list", "--json"]
        client_env = {k: v for k, v in env.items() if k in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT",
                                                               "PATH", "HOME", "USERPROFILE", "TEMP", "TMP")}
        client_env["SERVICE_LASSO_CORE_TOKEN"] = credential
        job = OwnedJob(args, cwd=home, env=client_env,
                       stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        proc = job.process
        if not requested.wait(15):
            raise ValueError("CLI request not observed")
        root = Held(proc.pid, launcher, launcher_sha)
        deadline = time.monotonic() + 5
        while image is None and time.monotonic() < deadline:
            for pid, ppid in parents().items():
                if ppid == proc.pid:
                    try:
                        image = child(root, pid, cli, cli_sha)
                        break
                    except (OSError, ValueError):
                        pass
            if image is None:
                time.sleep(.02)
        if image is None:
            raise ValueError("installed CLI identity unavailable")
        release.set()
        stdout, stderr = proc.communicate(timeout=20)
        if credential.encode() in stdout + stderr:
            raise ValueError("CLI credential disclosure")
        if denied:
            if proc.returncode != 1 or stdout:
                raise ValueError("CLI denial")
        else:
            if proc.returncode != 0 or b'"demo"' not in stdout:
                raise ValueError("CLI service read")
            json.loads(stdout)
        job.wait_empty([root, image], 10)
        job.close(); job = None
        return {"launcher": launcher_sha, "cli": cli_sha, "denied": denied}
    finally:
        release.set()
        relay.shutdown(); thread.join(timeout=5); relay.server_close()
        try:
            if job is not None:
                job.abort([item for item in (root, image) if item])
        finally:
            if image:
                image.close()
            if root:
                root.close()
