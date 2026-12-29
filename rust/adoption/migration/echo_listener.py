"""Wait for the previous Echo owner before issuing a single read."""
from http.client import HTTPConnection
import os
import json
import time


def check_owner(pid):
    if os.waitid(os.P_PID, pid, os.WEXITED | os.WNOHANG | os.WNOWAIT):
        raise ChildProcessError("Echo exited before listener readiness")


def connect(pid, port, deadline):
    while True:
        left = deadline - time.monotonic()
        if left <= 0:
            raise TimeoutError("Echo listener readiness deadline")
        check_owner(pid)
        client = HTTPConnection("127.0.0.1", port, timeout=min(3, left))
        try:
            client.connect()
        except ConnectionRefusedError:
            client.close()
            time.sleep(min(.025, max(0, deadline - time.monotonic())))
            continue
        except BaseException:
            client.close()
            raise
        try:
            check_owner(pid)
            left = deadline - time.monotonic()
            if left <= 0:
                raise TimeoutError("Echo listener readiness deadline")
            client.sock.settimeout(min(3, left))
            return client
        except BaseException:
            client.close()
            raise


def read_history(client, expected):
    client.request("GET", "/sqlite")
    response = client.getresponse()
    assert response.status == 200
    events = json.loads(response.read(262145))["events"]
    seen = {e["id"]: (e["kind"], e["detail"], e["createdAt"]) for e in events}
    assert seen and all(seen.get(row[0]) == row[1:] for row in expected)
