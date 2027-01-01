"""Native per-Job completion port; messages are best-effort hints only."""
import ctypes
from ctypes import wintypes
import os

if os.name != 'nt':
    raise RuntimeError('Windows native Job hints required')

kernel=ctypes.WinDLL('kernel32',use_last_error=True)
HANDLE=wintypes.HANDLE


def signature(name, restype, *args):
    fn=getattr(kernel,name);fn.restype=restype;fn.argtypes=args
    return fn


create=signature('CreateIoCompletionPort',HANDLE,HANDLE,HANDLE,ctypes.c_size_t,wintypes.DWORD)
configure=signature('SetInformationJobObject',wintypes.BOOL,HANDLE,ctypes.c_int,ctypes.c_void_p,wintypes.DWORD)
get=signature('GetQueuedCompletionStatus',wintypes.BOOL,HANDLE,ctypes.POINTER(wintypes.DWORD),
              ctypes.POINTER(ctypes.c_size_t),ctypes.POINTER(ctypes.c_void_p),wintypes.DWORD)
close=signature('CloseHandle',wintypes.BOOL,HANDLE)


class Association(ctypes.Structure):
    _fields_=[('key',ctypes.c_void_p),('port',HANDLE)]


class Port:
    def __init__(self,job):
        self.handle=create(HANDLE(ctypes.c_void_p(-1).value),None,0,1)
        if not self.handle: raise ValueError('job hints unavailable')
        association=Association(ctypes.c_void_p(1),self.handle)
        if not configure(job.handle,7,ctypes.byref(association),ctypes.sizeof(association)):
            close(self.handle);self.handle=None
            raise ValueError('job hints unavailable')

    def next_process(self,timeout_ms):
        message=wintypes.DWORD();key=ctypes.c_size_t();value=ctypes.c_void_p()
        if not get(self.handle,ctypes.byref(message),ctypes.byref(key),ctypes.byref(value),timeout_ms):
            if ctypes.get_last_error()==258: return None
            raise ValueError('job hints unavailable')
        if key.value!=1: raise ValueError('job hints unavailable')
        if message.value!=6: return None
        pid=value.value
        if not isinstance(pid,int) or pid<=1: raise ValueError('job hints unavailable')
        return pid

    def close(self):
        if self.handle:
            handle,self.handle=self.handle,None
            if not close(handle): raise ValueError('job hints unavailable')
