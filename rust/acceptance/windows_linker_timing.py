"""Conservatively bound root-to-verified-Job exit from the last live observation."""
import time
import math


class TimedProcess:
    def __init__(self, process, timing, clock):
        self.process, self.timing, self.clock = process, timing, clock
    def __getattr__(self, name): return getattr(self.process, name)
    def poll(self):
        before = self.clock()
        code = self.process.poll()
        if code is None:
            self.timing["lastAlive"] = before
        elif self.timing.get("rootObserved") is None:
            self.timing["rootObserved"] = self.clock()
        return code


class TimedJob:
    def __init__(self, job, timing, extra, after_close=lambda: None, clock=time.monotonic):
        self.job, self.timing, self.extra, self.after_close, self.clock = job, timing, extra, after_close, clock
        self.process = TimedProcess(job.process, timing, clock)
    def __getattr__(self, name): return getattr(self.job, name)
    def wait_empty(self, handles, timeout):
        self.job.wait_empty([*handles, *self.extra()], timeout)
        self.timing["jobVerified"] = self.clock()
    def close(self):
        self.job.close()
        self.after_close()
    def abort(self, handles):
        self.job.abort([*handles, *self.extra()])
        self.after_close()


def elapsed_ms(timing):
    start, observed, end = timing.get("lastAlive"), timing.get("rootObserved"), timing.get("jobVerified")
    if any(type(value) not in (int, float) for value in (start, observed, end)) or not start <= observed <= end:
        return "unavailable"
    value = math.ceil((end - start) * 1000)
    return value if 0 <= value <= 86400000 else "unavailable"
