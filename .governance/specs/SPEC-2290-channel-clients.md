# Signed update client continuity (#2290)

Active under SPEC-2202 R5–R7 and #2253. Extend the unattended signed-channel
trial to keep one unmodified MCP SDK client, one native browser session and
one supervised service alive through all worker replacements. Require actual
reads before update, after failed trial restoration, successful automatic
activation, worker recovery and repeated-exit rollback. Compare service
identity and observable healthy state at every boundary. Use an independently
built same-protocol policy binary, not synthetic changes to executable bytes.
Require complete machine-readable evidence and bounded teardown, preserve
the existing changed-byte refusal and offline restoration checks. Only the
test drivers use Node and Python. All signing keys, tokens, catalogs, ports
and data are disposable. Linux proof is separate from Windows and macOS
qualification, published clients, production channels and deployment.
