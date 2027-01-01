import http.client
import http.server
import threading
import time
import unittest
from windows_reload_relay_evidence import JoinedRelay, RelayEvidence, validate_receipt
from windows_reload_driver import recording_connection

BASE = '/api/operator/v2/services/demo/'
GOOD = [('POST', BASE+'preview', '{"actionId":"service_reload"}', 200),
        ('POST', BASE+'execute', '{}', 200)]
PLANS = [{'targets':['demo']}]
SUBMISSIONS = [{'operation':{'actionId':'service_reload'}}]


def recorded(rows):
    evidence = RelayEvidence()
    for method, path, body, status in rows:
        request = evidence.begin(method, path, body)
        evidence.complete(request, status)
    return evidence


def project(evidence, rows=GOOD, phase='before-replacement', dimensions=None, plans=PLANS, submissions=SUBMISSIONS):
    return evidence.project(phase, dimensions or [80,24], plans,
                            [(method,path,status) for method,path,_,status in rows], submissions)


class Evidence(unittest.TestCase):
    def test_real_request_interface(self):
        class Response:
            status = 200
            def read(self): return b'{}'
        class Connection:
            def request(self, *args, **kwargs): pass
            def getresponse(self): return Response()
        evidence = RelayEvidence()
        conn = recording_connection(Connection, [], None, evidence)()
        for method,path,body,_ in GOOD:
            conn.request(method,path,body.encode())
            conn.getresponse().read()
        self.assertEqual(project(evidence)['demoExecute'], 1)

    def test_refusals(self):
        other = '/api/operator/v2/services/other/'
        bad = [GOOD + [GOOD[0]], GOOD + [('POST', other+'preview', '{}', 200)], list(reversed(GOOD)),
               [('POST', BASE+'preview', '{"actionId":"other"}', 200),GOOD[1]],
               [GOOD[0],('POST', BASE+'execute', '{}', 500)]]
        for rows in bad:
            with self.assertRaises(ValueError): project(recorded(rows), rows)
        with self.assertRaises(ValueError): project(recorded(GOOD), plans=[{'targets':['other']}])
        with self.assertRaises(ValueError): project(recorded(GOOD), submissions=[{'operation':{'actionId':'other'}}])
        with self.assertRaises(ValueError): project(recorded(GOOD), phase='new-terminal-post-replacement')
        with self.assertRaises(ValueError): project(recorded(GOOD), dimensions=[80.0,24])
        with self.assertRaises(ValueError): project(recorded(GOOD), rows=list(reversed(GOOD)))
        evidence = recorded(GOOD); evidence.begin('GET','/other',None)
        with self.assertRaises(ValueError): project(evidence)

    def test_receipt_binding_and_phase_checks(self):
        import copy
        keys = ("host", "testSourceRevision", "runId", "runAttempt", "coreRevision", "coreArchive",
                "gatewayImage", "workerImage", "tuiRevision", "tuiArchive", "tuiImage")
        binding = {key: "fixed" for key in keys}
        native = lambda w,h: dict(columns=w, rows=h, action="service_reload", status="succeeded", executePosts=1)
        keyboard = dict(binding, baseline=native(80,24), runs=[native(80,24),native(120,36)])
        row = dict(binding, qualified=False, scope="fixed-relay-proof", phases=[
            dict(phase=phase, dimensions=dimensions, demoPreview=1, reloadAction=1, demoTarget=1, demoExecute=1, otherTarget=0)
            for phase, dimensions in (("before-replacement",[80,24]), ("same-terminal-post-replacement",[80,24]),
                                      ("new-terminal-post-replacement",[120,36]))])
        validate_receipt(row, keyboard)
        for mutate in (lambda r:r.update(coreArchive="other"), lambda r:r["phases"][0].update(otherTarget=1),
                       lambda r:r["phases"].reverse(), lambda r:r["phases"][0].update(demoExecute=True),
                       lambda r:r["phases"][0].update(dimensions=[80.0,24])):
            altered=copy.deepcopy(row); mutate(altered)
            with self.assertRaises(ValueError): validate_receipt(altered, keyboard)
        changed=copy.deepcopy(keyboard); changed["runs"][1]["columns"]=80
        with self.assertRaises(ValueError): validate_receipt(row, changed)

    def test_final_verifier_reads_and_binds_artifacts(self):
        import copy, json, runpy, tempfile
        from pathlib import Path
        from unittest.mock import patch
        verify = runpy.run_path(str(Path(__file__).resolve().parents[2] / "scripts/verify-windows-installed.py"))["verify_relay_artifacts"]
        keys = ("host", "testSourceRevision", "runId", "runAttempt", "coreRevision", "coreArchive",
                "gatewayImage", "workerImage", "tuiRevision", "tuiArchive", "tuiImage")
        binding = {key:"fixed" for key in keys}
        native = lambda w,h: dict(columns=w, rows=h, action="service_reload", status="succeeded", executePosts=1)
        keyboard = dict(binding, baseline=native(80,24), runs=[native(80,24),native(120,36)])
        relay = dict(binding, qualified=False, scope="fixed-relay-proof", phases=[
            dict(phase=phase, dimensions=dimensions, demoPreview=1, reloadAction=1, demoTarget=1, demoExecute=1, otherTarget=0)
            for phase,dimensions in (("before-replacement",[80,24]), ("same-terminal-post-replacement",[80,24]),
                                     ("new-terminal-post-replacement",[120,36]))])
        final = {"keyboardReload":{"baseline":keyboard["baseline"],"runs":keyboard["runs"]}}
        with tempfile.TemporaryDirectory() as root, patch("windows_partial_progress.validate") as validate:
            output=Path(root); (output/"keyboard-progress.json").write_text(json.dumps(keyboard))
            (output/"relay-proof.json").write_text(json.dumps(relay))
            verify(output, final, binding); validate.assert_called_once_with(keyboard,binding)
            altered=copy.deepcopy(relay); altered["coreArchive"]="other"
            (output/"relay-proof.json").write_text(json.dumps(altered))
            with self.assertRaises(ValueError): verify(output,final,binding)
            (output/"relay-proof.json").unlink()
            with self.assertRaises(FileNotFoundError): verify(output,final,binding)

    def test_joined_relay_waits_for_delayed_handler(self):
        started, release, completed = threading.Event(), threading.Event(), threading.Event()
        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self,*_): pass
            def do_GET(self):
                started.set(); release.wait(5)
                self.send_response(200); self.end_headers(); completed.set()
        server = JoinedRelay(('127.0.0.1',0),Handler); server.daemon_threads = True
        worker = threading.Thread(target=server.serve_forever); worker.start()
        def client():
            conn=http.client.HTTPConnection('127.0.0.1',server.server_port,timeout=5)
            try: conn.request('GET','/'); conn.getresponse().read()
            finally: conn.close()
        client_thread = threading.Thread(target=client); client_thread.start()
        self.assertTrue(started.wait(5)); server.shutdown(); worker.join(5)
        closer = threading.Thread(target=server.server_close); closer.start()
        time.sleep(.05); self.assertTrue(closer.is_alive())
        release.set(); closer.join(5); client_thread.join(5)
        self.assertFalse(closer.is_alive()); self.assertTrue(completed.is_set())


if __name__ == '__main__': unittest.main()
