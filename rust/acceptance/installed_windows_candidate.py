"""Closed source identities for this isolated Windows development candidate."""
CORE = "0b8449f58bdf9dee7f0f33dd418b26f32de15083"
TUI = "ff760e77d644e23588613a66f2d2ccf707b10d3b"
TUI_TREE = "5a7a652bc87b37a0dd67fc3332b2ec0b0b0edfb2"
BUILDER = "089ac0d404996d6eaed11bb9e2ef6a5a9b661e72"
BUILDER_TREE = "95dadd887fcc6812de2cc9600cc6b86c7b45a346"
BUILDER_SHA256 = "d9e1d67cd443e517b95cc89b750db010609cdef16b70ddcadd89a02f4ee4b87e"
PRODUCER = dict(scope="separate-development-producer", revision=BUILDER, tree=BUILDER_TREE,
                scriptSha256=BUILDER_SHA256, tuiTree=TUI_TREE)


def apply(recipe):
    recipe["REVISIONS"]["core"] = CORE
    recipe["REVISIONS"]["tui"] = TUI
