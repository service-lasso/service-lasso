# SPEC-2797-U: Generated upstream configuration-save reproduction

Status: active, issue #2797. This is a test-only follow-up to the separate
single-save attribution, not product or release qualification.

## U1 — Exact upstream scenario

In a new private hosted Windows fixture, check out unmodified TUI revision
`5d4598e3ac3265dd2e471d835c5bf51016c00490` and Core revision
`5fae004d61127b7d7f369d9d27627dcb163950b5`. Reproduce the ordinary upstream
Windows environment and run its unchanged `--suite all` command with the same
Node, Go, Python and pinned ConPTY setup, Core source-build fixture helper,
request construction and generated service. Preserve the original suite
ordering and lifecycle actions before the config-history seed. Never retry a
write in one workspace or alter the source request, process, or setup to make
it pass. Validate both exact source identities and clean inputs.

## U2 — Closed evidence and boundaries

Record the actual suite result and config-history-seed step/status as a closed,
bounded receipt with exact source identities and the fresh hosted execution
identity. Run output and the raw upstream summary remain private and ephemeral;
only allowlisted classifications are retained, never credentials, configuration,
paths, or terminal frames. If the seed is not reached or the receipt is missing,
mark it unavailable rather than infer a result. The original Windows 500 and
separate single-save Linux/Windows 200 controls remain unchanged and distinct.
One new result does not identify the cause or qualify a product. Do not weaken
assertions, change existing workflows, touch user workspaces, release, or deploy.
The workflow and its parser require distinct review before hosted execution.
