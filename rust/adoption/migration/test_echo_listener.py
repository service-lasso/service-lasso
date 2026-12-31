import os
import socket
import subprocess
import sys
import threading
import time
import unittest
from echo_listener import connect, read_history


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

    def test_bad_and_incomplete_history_is_not_retried(self):
        cases = [b"not-json", b'{}', b'{"events":[]}',
                 b'{"events":[{"id":1,"kind":"wrong","detail":"d","createdAt":"t"}]}']
        for body in cases:
            with self.subTest(body=body), socket.socket() as server, subprocess.Popen(
                    [sys.executable, "-c", "import time;time.sleep(10)"]) as child:
                server.bind(("127.0.0.1", 0))
                server.listen()
                requests = []
                def respond():
                    peer, _ = server.accept()
                    with peer:
                        requests.append(peer.recv(4096))
                        peer.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: " +
                                     str(len(body)).encode() + b"\r\n\r\n" + body)
                thread = threading.Thread(target=respond)
                thread.start()
                try:
                    client = connect(child.pid, server.getsockname()[1], time.monotonic() + 2)
                    try:
                        with self.assertRaises((ValueError, KeyError, AssertionError)):
                            read_history(client, [(1, "k", "d", "t")])
                    finally:
                        client.close()
                    thread.join(timeout=2)
                    self.assertEqual(len(requests), 1)
                    self.assertTrue(requests[0].startswith(b"GET /sqlite "))
                finally:
                    child.terminate()
                    thread.join(timeout=2)


if __name__ == "__main__":
    unittest.main()
