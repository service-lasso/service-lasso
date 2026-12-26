"""Wait for the previous Echo owner before issuing a single read."""
from http.client import HTTPConnection
import os
import time


def connect(pid, port, deadline):
    while True:
        left = deadline - time.monotonic()
        if left <= 0:
            raise TimeoutError("Echo listener readiness deadline")
        if os.waitid(os.P_PID, pid, os.WEXITED | os.WNOHANG | os.WNOWAIT):
            raise ChildProcessError("Echo exited before listener readiness")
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
        return client
