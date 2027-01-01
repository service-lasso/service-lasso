"""One monotonic deadline for an owned root and its complete Job exit."""
import time


def remaining(deadline, clock):
    value=deadline-clock()
    if value<=0:
        raise TimeoutError('owned Job cleanup deadline')
    return value


def drain(process, job, handles, deadline, clock=time.monotonic):
    process.wait(timeout=remaining(deadline,clock))
    job.wait_empty(handles,remaining(deadline,clock))
    remaining(deadline,clock)  # A late successful observation is not in budget.
