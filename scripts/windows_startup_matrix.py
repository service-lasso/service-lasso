"""Independent factors for the Windows startup diagnostic, never qualification."""
BASE = dict(outerJob=True, job=False, catalog=False, workspace="absent", cache="absent", mcp=False,
            temp="staging", workspaceName="workspace-eof", rootPrefix="native-core-proof-")


def variant(**changes):
    return dict(BASE, **changes)


# The no-extra-Job control runs last: its whole process tree is not asserted.
CASES = {
    "outer-job": variant(),
    "owned-job": variant(job=True),
    "catalog": variant(catalog=True),
    "workspace-existing": variant(workspace="existing"),
    "inherited-cache": variant(workspace="existing", cache="python"),
    "private-workspace": variant(workspace="private"),
    "private-cache": variant(workspace="private", cache="python"),
    "private-product-cache": variant(workspace="private", cache="product"),
    "mcp": variant(mcp=True),
    "temp-root": variant(temp="home"),
    "workspace-name": variant(workspaceName="workspace"),
    "root-name": variant(rootPrefix="installed-routes-"),
    "combined": variant(job=True, catalog=True, workspace="existing", cache="python", mcp=True, workspaceName="workspace"),
    "combined-home-temp": variant(job=True, catalog=True, workspace="existing", cache="python", mcp=True,
                                  workspaceName="workspace", temp="home", rootPrefix="installed-routes-"),
    "control": variant(outerJob=False),
}
