"""Closed failure-only relay observations associated with generated key writes."""
import threading

KINDS = ('discovery', 'context', 'availability', 'preview', 'otherTarget')
STATUSES = {'success', 'client-error', 'server-error', 'other'}
COUNTS = {'zero', 'one', 'multiple', 'unavailable'}
LIMIT = 128


def count(value):
    return 'zero' if value == 0 else 'one' if value == 1 else 'multiple'


def kind(method, url):
    if type(method) is not str or type(url) is not str: return None
    path = url.split('?', 1)[0]
    if method == 'GET' and path == '/api/operator/v2/discovery': return 'discovery'
    if method == 'GET' and path == '/api/operator/v2/reconciliation-context': return 'context'
    if method == 'GET' and path == '/api/operator/v2/services/demo/lifecycle-availability': return 'availability'
    if method == 'POST' and path == '/api/operator/v2/services/demo/preview': return 'preview'
    if (path.startswith('/api/operator/v2/services/') and
            ((method == 'POST' and path.endswith('/preview')) or
             (method == 'GET' and path.endswith('/lifecycle-availability')))):
        return 'otherTarget'
    return None


class Evidence:
    def __init__(self):
        self.lock = threading.Lock()
        self.generation = 0
        self.current = None
        self.next_token = 0
        self.pending = {}
        self.invalid = False
        self.rows = {key: {'writes': 0, 'writeFailed': False, 'ambiguous': False, 'counts': {name: [] for name in KINDS}}
                     for key in ('f8', 'reload')}

    def key(self, value):
        label = 'f8' if value == b'\x1b[19~' else 'reload' if value == b'R' else None
        with self.lock:
            for _, previous, _ in self.pending.values():
                if previous is not None: self.rows[previous]['ambiguous'] = True
            self.generation += 1
            self.current = label
            if label is not None:
                row = self.rows[label]
                row['writes'] += 1
                if self.pending: row['ambiguous'] = True
            return label

    def failed_key(self, label):
        if label is None: return
        with self.lock:
            self.rows[label]['writeFailed'] = True
            self.rows[label]['ambiguous'] = True

    def begin(self, method, url):
        selected = kind(method, url)
        if selected is None: return None
        with self.lock:
            if len(self.pending) >= LIMIT * 2 or self.next_token >= LIMIT * len(KINDS) * 2:
                self.invalid = True
                return None
            self.next_token += 1
            token = self.next_token
            self.pending[token] = (self.generation, self.current, selected)
            return token

    def complete(self, token, status):
        if token is None: return
        with self.lock:
            record = self.pending.pop(token, None)
            if record is None:
                self.invalid = True
                return
            generation, label, selected = record
            if label is None: return
            row = self.rows[label]
            if generation != self.generation or type(status) is not int or not 100 <= status <= 599:
                row['ambiguous'] = True
                return
            value = 'success' if status == 200 else 'client-error' if 400 <= status < 500 else 'server-error' if status >= 500 else 'other'
            values = row['counts'][selected]
            if len(values) >= LIMIT: row['ambiguous'] = True
            else: values.append(value)

    def snapshot(self):
        with self.lock:
            pending = {label for _, label, _ in self.pending.values() if label is not None}
            output = {'association': 'send-invocation-epoch'}
            for key, row in self.rows.items():
                available = row['writes'] == 1 and not self.invalid and not row['writeFailed'] and not row['ambiguous'] and key not in pending
                categories = {name: {'count': count(len(values)), 'statuses': sorted(set(values))}
                              if available else {'count': 'unavailable', 'statuses': []}
                              for name, values in row['counts'].items()}
                output[key] = {'keyCalls': 'unavailable' if row['writeFailed'] else count(row['writes']), 'requests': categories}
            return output


def validate(value):
    if (type(value) is not dict or set(value) != {'association', 'f8', 'reload'}
            or value['association'] != 'send-invocation-epoch'):
        raise ValueError('key evidence unavailable')
    for row in (value['f8'], value['reload']):
        if (type(row) is not dict or set(row) != {'keyCalls', 'requests'} or row['keyCalls'] not in COUNTS
                or type(row['requests']) is not dict or set(row['requests']) != set(KINDS)):
            raise ValueError('key evidence unavailable')
        for item in row['requests'].values():
            if (type(item) is not dict or set(item) != {'count', 'statuses'} or item['count'] not in COUNTS
                    or type(item['statuses']) is not list or item['statuses'] != sorted(set(item['statuses']))
                    or not set(item['statuses']) <= STATUSES or (item['count'] in {'zero', 'unavailable'} and item['statuses'])
                    or (item['count'] in {'one', 'multiple'} and not item['statuses'])
                    or (row['keyCalls'] != 'one' and item['count'] != 'unavailable')):
                raise ValueError('key evidence unavailable')
