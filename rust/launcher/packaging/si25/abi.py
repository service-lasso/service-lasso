"""Closed ELF ABI parser for generated ARM64 feasibility artifacts."""
import re


def parse(text):
    sections=text.split('Version needs section',1)
    needs_text=sections[1] if len(sections)==2 else ''
    entries=re.findall(r'Name: GLIBC_([0-9]+(?:\.[0-9]+)+)\s+Flags: (\w+)\s+Version:\s*[0-9]+',needs_text)
    if needs_text.count('Name: GLIBC_') != len(entries):
        raise ValueError('version needs unavailable')
    if any(flag not in ('none','WEAK') for _,flag in entries):
        raise ValueError('version flags unavailable')
    needs=bool(re.search(r'Version needs section',text))
    needed=re.findall(r'Shared library: \[(.*?)\]',text)
    interpreter=re.findall(r'Requesting program interpreter:',text)
    if not entries and (needs or needed or interpreter):
        raise ValueError('version needs unavailable')
    strong=sorted({version for version,flag in entries if flag=='none'},key=lambda s:tuple(map(int,s.split('.'))))
    weak=sorted({version for version,flag in entries if flag=='WEAK'},key=lambda s:tuple(map(int,s.split('.'))))
    if any(tuple(map(int,v.split('.')))>(2,35) for v in strong):
        raise ValueError('glibc baseline exceeded')
    return {'strongMax':strong[-1] if strong else None,'weak':weak}
