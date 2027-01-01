"""Best-effort Job creation hints; a hint is never process identity or exit proof."""
import threading


class Hints:
    def __init__(self, port, inspect):
        self.port, self.inspect = port, inspect
        self.stop_event = threading.Event()
        self.failed = False
        self.closed = False
        self.thread = threading.Thread(target=self._run, daemon=True)
        try:
            self.thread.start()
        except BaseException:
            self.port.close()
            raise

    def _run(self):
        try:
            while not self.stop_event.is_set():
                pid = self.port.next_process(50)
                if pid is not None:
                    self.inspect(pid)
        except BaseException:
            self.failed = True

    def close(self):
        if self.closed:
            if self.failed: raise ValueError('job hints unavailable')
            return
        self.stop_event.set()
        self.thread.join(5)
        if self.thread.is_alive():
            self.failed = True
            raise ValueError('job hint shutdown unavailable')
        self.port.close()
        self.closed = True
        if self.failed:
            raise ValueError('job hints unavailable')


def attach(job, inspect):
    from windows_job_completion import Port
    return Hints(Port(job), inspect)


class Handoff:
    """Transfer held candidates until closed; late arrivals remain with sender."""
    def __init__(self):
        self.lock = threading.Lock()
        self.open = True
        self.overflow = False
        self.items = []

    def offer(self, item):
        with self.lock:
            if not self.open:
                return False
            if len(self.items) >= 16:
                self.overflow = True
                return False
            self.items.append(item)
            return True

    def close(self):
        with self.lock:
            self.open = False
            items, self.items = self.items, []
            return items
