"""Exact original generated phase bytes, created with held private security."""
from contextlib import ExitStack
import json
from pathlib import Path
from prior_reader import PHASES


def encode(value):return json.dumps(value,separators=(',',':')).encode()


def files(phase):
    if phase not in PHASES:raise ValueError('phase unavailable')
    current={'schemaVersion':'service-lasso.native-state.v1','generation':0,'documents':{}}
    after=dict(current,generation=1,minimumReaderVersion=3)
    journal={'schema':'service-lasso.native-journal.v1','before':current,'after':after}
    state=after if phase in ('published','accepted','committed') else current
    accepted=after if phase in ('accepted','committed') else current
    result={'state.json':encode(state),'accepted.json':encode(accepted)}
    if phase in ('candidate','restaged'):result['candidate.json']=encode(after)
    if phase in ('staged-journal','partial-journal'):
        raw=encode(journal);result['candidate.json']=raw if phase=='staged-journal' else raw[:len(raw)//2]
    if phase in ('journal','restaged','published','accepted'):result['journal.json']=encode(journal)
    return result


def create(root,phase,backend):
    root=Path(root)
    if not root.is_absolute():raise ValueError('phase unavailable')
    expected=files(phase);parent_path=root/'.service-lasso'/'native-state'
    with ExitStack() as stack:
        parent=stack.enter_context(backend.parent(parent_path))
        descriptor=stack.enter_context(parent.descriptor());key=descriptor.key
        parent.verify();held=[]
        for name,raw in expected.items():
            item=stack.enter_context(parent.create(name,raw,descriptor))
            item.verify(raw,key);parent.verify();held.append((item,raw))
        with parent.descriptor() as after:
            if after.key!=key:raise ValueError('phase unavailable')
        for item,raw in held:item.verify(raw,key)
        parent.verify()
