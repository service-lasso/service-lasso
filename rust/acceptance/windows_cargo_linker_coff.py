"""Validate native generated COFF object and its containing archive bytes."""
import hashlib

LIMIT=16*1024*1024
MACHINES={'win32-x64':0x8664,'win32-arm64':0xaa64}


def inspect_object(raw,host):
    if type(raw) is not bytes or host not in MACHINES or not 20<=len(raw)<=LIMIT:
        raise ValueError('native object unavailable')
    machine=int.from_bytes(raw[:2],'little');sections=int.from_bytes(raw[2:4],'little')
    optional=int.from_bytes(raw[16:18],'little')
    if machine!=MACHINES[host] or not 1<=sections<=4096 or optional!=0:
        raise ValueError('native object unavailable')
    if 20+sections*40>len(raw): raise ValueError('native object unavailable')
    return hashlib.sha256(raw).hexdigest()


def inspect_archive(raw,member,host):
    object_sha=inspect_object(member,host)
    if type(raw) is not bytes or not 8<len(raw)<=LIMIT or not raw.startswith(b'!<arch>\n'):
        raise ValueError('native archive unavailable')
    offset=8;matches=0;count=0
    while offset<len(raw):
        if offset+60>len(raw) or raw[offset+58:offset+60]!=b'`\n': raise ValueError('native archive unavailable')
        field=raw[offset+48:offset+58].strip()
        if not field or not field.isdigit(): raise ValueError('native archive unavailable')
        size=int(field);start=offset+60;end=start+size
        if end>len(raw): raise ValueError('native archive unavailable')
        if raw[start:end]==member: matches+=1
        count+=1
        if count>100000: raise ValueError('native archive unavailable')
        offset=end+(size%2)
    if offset!=len(raw) or matches!=1: raise ValueError('native archive unavailable')
    return {'objectSha256':object_sha,'archiveSha256':hashlib.sha256(raw).hexdigest(),
            'objectInArchive':True,'nativeMachine':True}
