"""Drain generated child pipes while retaining a strictly bounded prefix."""
import threading


class Capture:
    def __init__(self, streams, limit):
        if type(limit) is not int or limit < 0:
            raise ValueError('capture unavailable')
        self.rows = [dict(data=bytearray(), overflow=False, error=False) for _ in streams]
        self.threads = []
        self.streams = streams
        self.started = 0
        for stream, row in zip(streams, self.rows):
            def drain(source=stream, result=row):
                try:
                    while True:
                        data = source.read(65536)
                        if not data: break
                        room = max(0, limit - len(result['data']))
                        result['data'].extend(data[:room])
                        if len(data) > room: result['overflow'] = True
                except BaseException:
                    result['error'] = True
                finally:
                    try: source.close()
                    except BaseException: result['error'] = True
            thread = threading.Thread(target=drain, daemon=True)
            self.threads.append(thread)

    def start(self):
        for thread in self.threads:
            thread.start()
            self.started += 1

    def finish(self, deadline, clock):
        for stream in self.streams[self.started:]:
            stream.close()
        for thread in self.threads[:self.started]:
            delay = deadline - clock()
            if delay <= 0: raise TimeoutError('capture unavailable')
            thread.join(delay)
            if thread.is_alive(): raise TimeoutError('capture unavailable')
        if (self.started != len(self.threads) or clock() >= deadline
                or any(row['overflow'] or row['error'] for row in self.rows)):
            raise ValueError('capture unavailable')
        return tuple(bytes(row['data']) for row in self.rows)
