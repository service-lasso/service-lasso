"""Per-key relay observations remain bounded and never retain URLs."""
from copy import deepcopy
import json
import unittest

import windows_reload_key_evidence as evidence
from windows_reload_driver import observed_session, recording_connection


class Keys(unittest.TestCase):
    def call(self, observer, method, path, status):
        token = observer.begin(method, path)
        observer.complete(token, status)

    def test_post_reload_discovery_context_and_availability(self):
        observer = evidence.Evidence()
        observer.key(b'\x1b[19~')
        self.call(observer, 'GET', '/api/operator/v2/discovery?metadata=cas&mutations=cas&plans=queue', 200)
        self.call(observer, 'GET', '/api/operator/v2/reconciliation-context', 200)
        observer.key(b'R')
        self.call(observer, 'GET', '/api/operator/v2/discovery?metadata=cas&mutations=cas&plans=queue', 503)
        self.call(observer, 'GET', '/api/operator/v2/services?private=redacted', 200)
        self.call(observer, 'GET', '/api/operator/v2/reconciliation-context', 200)
        self.call(observer, 'GET', '/api/operator/v2/reconciliation-context', 200)
        self.call(observer, 'GET', '/api/operator/v2/services/demo/lifecycle-availability', 200)
        self.call(observer, 'POST', '/api/operator/v2/services/other/preview', 403)
        result = observer.snapshot(); evidence.validate(result)
        reload = result['reload']['requests']
        self.assertEqual(reload['discovery'], {'count': 'one', 'statuses': ['server-error']})
        self.assertEqual(reload['context'], {'count': 'multiple', 'statuses': ['success']})
        self.assertEqual(reload['availability'], {'count': 'one', 'statuses': ['success']})
        self.assertEqual(reload['preview'], {'count': 'zero', 'statuses': []})
        self.assertEqual(reload['otherTarget'], {'count': 'one', 'statuses': ['client-error']})
        self.assertNotIn('redacted', json.dumps(result))
        self.assertNotIn('/api/', json.dumps(result))

    def test_cross_epoch_and_unfinished_are_unavailable(self):
        observer = evidence.Evidence(); observer.key(b'\x1b[19~')
        token = observer.begin('GET', '/api/operator/v2/discovery')
        observer.key(b'R'); observer.complete(token, 200)
        for row in (observer.snapshot()['f8'], observer.snapshot()['reload']):
            self.assertTrue(all(item['count'] == 'unavailable' for item in row['requests'].values()))
        observer = evidence.Evidence(); observer.key(b'R')
        observer.begin('GET', '/api/operator/v2/reconciliation-context')
        self.assertEqual(observer.snapshot()['reload']['requests']['context']['count'], 'unavailable')

    def test_duplicates_invalid_status_and_overflow_refuse_attribution(self):
        observer = evidence.Evidence(); observer.key(b'R'); observer.key(b'R')
        self.assertEqual(observer.snapshot()['reload']['keyCalls'], 'multiple')
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')
        observer = evidence.Evidence(); label = observer.key(b'R'); observer.failed_key(label)
        self.assertEqual(observer.snapshot()['reload']['keyCalls'], 'unavailable')
        for statuses in ([True], [200] * (evidence.LIMIT + 1)):
            observer = evidence.Evidence(); observer.key(b'R')
            for status in statuses: self.call(observer, 'GET', '/api/operator/v2/discovery', status)
            self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')
        observer = evidence.Evidence(); observer.key(b'R')
        for _ in range(evidence.LIMIT * 2 + 1): observer.begin('GET', '/api/operator/v2/discovery')
        self.assertEqual(len(observer.pending), evidence.LIMIT * 2)
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')

    def test_validator_refuses_unknown_values(self):
        observer = evidence.Evidence(); observer.key(b'R')
        value = observer.snapshot(); evidence.validate(value)
        for mutate in (lambda x: x['reload']['requests']['discovery'].update(count=True),
                       lambda x: x['reload']['requests']['discovery'].update(statuses=['private']),
                       lambda x: x['reload'].update(extra='private')):
            changed = deepcopy(value); mutate(changed)
            with self.assertRaises(ValueError): evidence.validate(changed)

    def test_recording_connection_preserves_response_and_completion(self):
        class Response:
            status = 503
            def read(self): self.length = 0; return b'generated-body'
        class Connection:
            def request(self, *args, **kwargs): pass
            def getresponse(self): return Response()
        observer = evidence.Evidence(); observer.key(b'R')
        connection = recording_connection(Connection, [], key_evidence=observer)()
        connection.request('GET', '/api/operator/v2/discovery?private=redacted')
        self.assertEqual(connection.getresponse().read(), b'generated-body')
        item = observer.snapshot()['reload']['requests']['discovery']
        self.assertEqual(item, {'count': 'one', 'statuses': ['server-error']})

    def test_partial_and_failed_reads_are_not_completed(self):
        class Response:
            status = 200
            length = 2
            def read(self):
                self.length -= 1
                return b'x'
        class Connection:
            def request(self, *args, **kwargs): pass
            def getresponse(self): return Response()
        observer = evidence.Evidence(); observer.key(b'R')
        connection = recording_connection(Connection, [], key_evidence=observer)()
        connection.request('GET', '/api/operator/v2/discovery')
        response = connection.getresponse()
        self.assertEqual(response.read(), b'x')
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')
        self.assertEqual(response.read(), b'x')
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'one')
        class BrokenResponse:
            status = 200
            def read(self): raise OSError('private')
        class BrokenConnection(Connection):
            def getresponse(self): return BrokenResponse()
        observer = evidence.Evidence(); observer.key(b'R')
        connection = recording_connection(BrokenConnection, [], key_evidence=observer)()
        connection.request('GET', '/api/operator/v2/discovery')
        with self.assertRaises(OSError): connection.getresponse().read()
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')
        class TruncatedResponse:
            status = 200
            length = 2
            def read(self): return b''
            def isclosed(self): return True
        class TruncatedConnection(Connection):
            def getresponse(self): return TruncatedResponse()
        observer = evidence.Evidence(); observer.key(b'R')
        connection = recording_connection(TruncatedConnection, [], key_evidence=observer)()
        connection.request('GET', '/api/operator/v2/discovery')
        self.assertEqual(connection.getresponse().read(), b'')
        self.assertEqual(observer.snapshot()['reload']['requests']['discovery']['count'], 'unavailable')

    def test_session_send_preserves_result_and_failure(self):
        class Session:
            def send(self, value):
                if value == b'R': raise OSError('private')
                return 'same-result'
        observer = evidence.Evidence()
        session = observed_session(Session, observer)()
        self.assertEqual(session.send(b'\x1b[19~'), 'same-result')
        with self.assertRaises(OSError): session.send(b'R')
        result = observer.snapshot(); evidence.validate(result)
        self.assertEqual(result['f8']['keyCalls'], 'one')
        self.assertEqual(result['reload']['keyCalls'], 'unavailable')


if __name__ == '__main__': unittest.main()
