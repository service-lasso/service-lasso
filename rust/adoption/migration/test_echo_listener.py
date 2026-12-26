import os
import socket
import subprocess
import sys
import threading
import time
import unittest
from echo_listener import connect


class Readiness(unittest.TestCase):
    def test_only_connection_refusal_retries(self):
        with socket.socket() as sock, subprocess.Popen(
                [sys.executable, "-c", "import time;time.sleep(10)"]) as child:
            try:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
                with self.assertRaises(TimeoutError):
                    connect(child.pid, port, time.monotonic() + .08)
                timer = threading.Timer(.08, sock.listen)
                timer.start()
                try:
                    client = connect(child.pid, port, time.monotonic() + 2)
                    client.close()
                finally:
                    timer.join()
                sock.settimeout(1)
                with sock.accept()[0] as peer:
                    self.assertEqual(peer.recv(1), b"")
            finally:
                child.terminate()

    def test_child_remains_reapable(self):
        with subprocess.Popen([sys.executable, "-c", "raise SystemExit(7)"]) as child:
            os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOWAIT)
            with self.assertRaises(ChildProcessError):
                connect(child.pid, 0, time.monotonic() + 2)
            self.assertEqual(child.wait(timeout=1), 7)


if __name__ == "__main__":
    unittest.main()
