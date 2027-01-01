"""Closed source identities for this isolated Windows development candidate."""
CORE = "0dc12d258cce7fe02c514d4ec40ecda36c07176c"
CLI = "54049431be9f75f549f32603907973622dff1f6d"
TUI = "6a68b2d512d099fc06edae0d635b94f7dcd30854"
TUI_TREE = "c1b243e46fbc33712e6cd4e2be944b889537583e"
BUILDER = "089ac0d404996d6eaed11bb9e2ef6a5a9b661e72"
BUILDER_TREE = "95dadd887fcc6812de2cc9600cc6b86c7b45a346"
BUILDER_SHA256 = "d9e1d67cd443e517b95cc89b750db010609cdef16b70ddcadd89a02f4ee4b87e"
PRODUCER = dict(scope="separate-development-producer", revision=BUILDER, tree=BUILDER_TREE,
                scriptSha256=BUILDER_SHA256, tuiTree=TUI_TREE)


def apply(recipe):
    recipe["REVISIONS"]["core"] = CORE
    recipe["REVISIONS"]["cli"] = CLI
    recipe["REVISIONS"]["tui"] = TUI


def bind_cli_manifest(output, cli, host):
    """Preserve the shared package recipe's CLI manifest contract."""
    import json
    from pathlib import Path
    manifest = json.loads((Path(output) / "cli/candidate.json").read_bytes())
    name = "service-lassoctl" + (".exe" if host.startswith("win32-") else "")
    executable, = [entry for entry in manifest["inventory"] if entry["path"] == name]
    if not (manifest["source"]["commit"] == cli["revision"] and manifest["target"] == host
            and manifest["assets"][0]["sha256"] == cli["sha256"]
            and manifest["productionCatalogAdmission"] is False):
        raise ValueError("CLI provenance")
    return {**cli, "binarySha256": executable["sha256"]}
