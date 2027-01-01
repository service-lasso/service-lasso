"""Fail-closed cleanup for one generated control's exclusively owned outer Job."""
def settle(job, handles, check=None):
    retained = [handle for handle in handles if handle is not None]
    first = None
    try:
        if job.active():
            job.abort(retained)
        else:
            job.close()
    except BaseException as error:
        first = error
    for handle in reversed(retained):
        try:
            handle.close()
        except BaseException as error:
            if first is None:
                first = error
    if check is not None:
        try:
            check()
        except BaseException as error:
            if first is None:
                first = error
    if first is not None:
        raise first
