"""Local relay-capture controls; no installed or platform qualification."""
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import threading
import unittest

from windows_reload_driver import recording_connection


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        value = json.dumps(dict(kind="accepted", body=json.loads(body))).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(value))); self.end_headers(); self.wfile.write(value)
    def do_GET(self):
        self.send_response(200); self.send_header("Content-Length", "2"); self.end_headers(); self.wfile.write(b"{}")


class Capture(unittest.TestCase):
    def test_records_only_execute_without_changing_response(self):
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True); thread.start()
        records = []
        connection = recording_connection(http.client.HTTPConnection, records)("127.0.0.1", server.server_port)
        path = "/api/operator/v2/services/demo/execute"
        try:
            body = {"idempotencyKey": "fixture-key", "planId": "fixture-plan"}
            connection.request("POST", path, json.dumps(body), {"Content-Type": "application/json"})
            response = connection.getresponse(); received = json.loads(response.read())
            self.assertEqual(received, dict(kind="accepted", body=body))
            self.assertEqual(records, [dict(path=path, body=body, response=received)])
            connection.request("GET", "/api/health")
            self.assertEqual(connection.getresponse().read(), b"{}")
            self.assertEqual(len(records), 1)
        finally:
            connection.close(); server.shutdown(); thread.join(); server.server_close()


if __name__ == "__main__":
    unittest.main()
