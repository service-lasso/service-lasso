"""Create only the two exact generated seed files using a held parent descriptor."""
from contextlib import ExitStack
from pathlib import Path
from windows_reader_seed_delta import FILES, RAW


def create(root, backend):
    root=Path(root)
    if not root.is_absolute():raise ValueError('private seed unavailable')
    parent_path=root/'.service-lasso'/'native-state'
    with ExitStack() as stack:
        parent=stack.enter_context(backend.parent(parent_path))
        descriptor=stack.enter_context(parent.descriptor());key=descriptor.key
        parent.verify();files=[]
        for full in FILES:
            name=full.rsplit('/',1)[-1]
            item=stack.enter_context(parent.create(name,RAW,descriptor))
            item.verify(RAW,key);parent.verify();files.append(item)
        with parent.descriptor() as after:
            if after.key!=key:raise ValueError('private seed unavailable')
        for item in files:item.verify(RAW,key)
        parent.verify()
