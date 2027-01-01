"""Phase-only hints for an exact held linker; no absence or output inference."""
import os

from windows_linker_events import Handoff, attach


def release(items):
    first=None
    for item in items:
        try: item.close()
        except BaseException as error:
            if first is None: first=error
    if first is not None: raise first


class PhaseWitness:
    def __init__(self, job, expected_path, expected_handle):
        self.job, self.expected_path, self.expected_handle = job, expected_path, expected_handle
        self.handoff=Handoff()
        self.watcher=attach(job,self.inspect)
        self.closed=False

    def inspect(self,pid):
        from windows_owned_members import HeldMember, image, member
        from windows_process_handles import open_process, QUERY, SYNCHRONIZE
        handle=open_process(QUERY|SYNCHRONIZE,False,pid)
        if not handle: return
        item=HeldMember(handle);keep=False
        try:
            if item.exited(0) or not member(item.handle,self.job): return
            first=image(item.handle)
            if (os.path.normcase(os.path.normpath(first))!=os.path.normcase(os.path.normpath(str(self.expected_path)))
                    or item.exited(0) or not member(item.handle,self.job)):
                return
            if image(item.handle)!=first: return
            self.expected_handle.verify()
            if item.exited(0) or not member(item.handle,self.job) or image(item.handle)!=first: return
            keep=self.handoff.offer(item)
        finally:
            if not keep: item.close()

    def settle(self):
        if self.closed: raise ValueError('phase witness unavailable')
        self.closed=True
        candidates=self.handoff.close()
        try:
            self.watcher.close()
            if self.handoff.overflow: raise ValueError('phase witness unavailable')
            self.expected_handle.verify()
            return candidates
        except BaseException:
            try: release(candidates)
            except BaseException: pass
            raise

    def close(self):
        candidates=self.handoff.close()
        try:
            self.watcher.close()
        finally:
            release(candidates)
        self.closed=True
