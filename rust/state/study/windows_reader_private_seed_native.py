"""Windows generated-only explicit owner/DACL seed-file backend."""
import ctypes
from ctypes import wintypes
from pathlib import Path
from windows_snapshot import HeldChain, Info, INVALID, kernel, security_api, _native_named_identity

kernel.WriteFile.argtypes=[wintypes.HANDLE,ctypes.c_void_p,wintypes.DWORD,ctypes.POINTER(wintypes.DWORD),ctypes.c_void_p]
kernel.FlushFileBuffers.argtypes=[wintypes.HANDLE]
kernel.SetFilePointerEx.argtypes=[wintypes.HANDLE,ctypes.c_int64,ctypes.c_void_p,wintypes.DWORD]
security_api.IsValidSid.argtypes=[ctypes.c_void_p];security_api.IsValidSid.restype=wintypes.BOOL
security_api.GetLengthSid.argtypes=[ctypes.c_void_p];security_api.GetLengthSid.restype=wintypes.DWORD
security_api.IsValidAcl.argtypes=[ctypes.c_void_p];security_api.IsValidAcl.restype=wintypes.BOOL

class Attributes(ctypes.Structure):
    _fields_=[('length',wintypes.DWORD),('descriptor',ctypes.c_void_p),('inherit',wintypes.BOOL)]

class Security:
    def __init__(self,handle):
        self.ptr=ctypes.c_void_p();owner=ctypes.c_void_p();dacl=ctypes.c_void_p()
        try:
            status=security_api.GetSecurityInfo(handle,1,5,ctypes.byref(owner),None,ctypes.byref(dacl),None,ctypes.byref(self.ptr))
            if status or not owner.value or not dacl.value or not self.ptr.value:raise ValueError('security unavailable')
            if not security_api.IsValidSid(owner) or not security_api.IsValidAcl(dacl):raise ValueError('security unavailable')
            sid_length=security_api.GetLengthSid(owner)
            acl_header=ctypes.string_at(dacl,8);acl_length=int.from_bytes(acl_header[2:4],'little')
            if not 0<sid_length<=65536 or not 8<=acl_length<=65535:raise ValueError('security unavailable')
            self.key=(ctypes.string_at(owner,sid_length),ctypes.string_at(dacl,acl_length))
        except BaseException as primary:
            try:self.close()
            except BaseException as cleanup:raise primary from cleanup
            raise
    def __enter__(self):return self
    def __exit__(self,*_):self.close()
    def close(self):
        if self.ptr.value:
            ptr=self.ptr;self.ptr=ctypes.c_void_p()
            if kernel.LocalFree(ptr):raise ValueError('security release unavailable')

class File:
    def __init__(self,path,raw,descriptor):
        self.path=path;self.handle=None
        try:
            attrs=Attributes(ctypes.sizeof(Attributes),descriptor.ptr,False)
            self.handle=kernel.CreateFileW(str(path),0xC0000000,1,ctypes.byref(attrs),1,0x00200080,None)
            if not self.handle or self.handle==INVALID:self.handle=None;raise ValueError('private file unavailable')
            data=ctypes.create_string_buffer(raw);written=wintypes.DWORD()
            if not kernel.WriteFile(self.handle,data,len(raw),ctypes.byref(written),None) or written.value!=len(raw):raise ValueError('private file unavailable')
            if not kernel.FlushFileBuffers(self.handle):raise ValueError('private file unavailable')
            self.identity=self._identity()
        except BaseException as primary:
            try:self.close()
            except BaseException as cleanup:raise primary from cleanup
            raise
    def __enter__(self):return self
    def __exit__(self,*_):self.close()
    def _identity(self):
        row=Info()
        if not self.handle or not kernel.GetFileInformationByHandle(self.handle,ctypes.byref(row)):
            raise ValueError('private file unavailable')
        index=(row.index_high<<32)|row.index_low;size=(row.size_high<<32)|row.size_low
        if row.attributes&0x410 or row.links!=1 or not index:raise ValueError('private file unavailable')
        return (row.volume,index,row.attributes,row.links,size,row.written.dwHighDateTime,row.written.dwLowDateTime)
    def verify(self,raw,key):
        before=self._identity()
        if before!=self.identity or _native_named_identity(self.path,False)!=before[:2] or before[4]!=len(raw):raise ValueError('private file changed')
        with Security(self.handle) as security:
            if security.key!=key:raise ValueError('private file security changed')
        if not kernel.SetFilePointerEx(self.handle,0,None,0):raise ValueError('private file unavailable')
        data=ctypes.create_string_buffer(len(raw));count=wintypes.DWORD()
        if not kernel.ReadFile(self.handle,data,len(raw),ctypes.byref(count),None) or count.value!=len(raw) or data.raw!=raw:
            raise ValueError('private file changed')
        if self._identity()!=before or _native_named_identity(self.path,False)!=before[:2]:raise ValueError('private file changed')
        with Security(self.handle) as security:
            if security.key!=key:raise ValueError('private file security changed')
    def close(self):
        if self.handle:
            handle,self.handle=self.handle,None
            if not kernel.CloseHandle(handle):raise ValueError('private file close unavailable')

class Parent:
    def __init__(self,path):
        self.path=Path(path);self.chain=HeldChain(self.path)
    def __enter__(self):return self
    def __exit__(self,*_):self.chain.close()
    def verify(self):self.chain.verify()
    def descriptor(self):return Security(self.chain.held[-1][1])
    def create(self,name,raw,descriptor):
        if name not in ('state.json','accepted.json','candidate.json','journal.json'):raise ValueError('private file unavailable')
        self.verify();return File(self.path/name,raw,descriptor)

class Backend:
    @staticmethod
    def parent(path):return Parent(path)
