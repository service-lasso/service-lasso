# Development · #2566 · Isolated local certificate setup

## P1 · Catalog custody
For #2261 on Linux x64 support only the exact shipped @localcert declaration,
the reviewed asset digest, its verified mkcert member and the two generation
selectors. Use Rust Installer and OwnedTask. No shell, caller arguments,
external stores, trust import, ACME, network issuance or new live grants.
Use a fresh private workspace only. Reject redirected, foreign, partial or
changed outputs and any changed declaration or program. Preserve failures.

## P2 · Evidence
Exercise denied selectors before acquisition, successful ordered generation,
ifMissing repeats, drift and alias refusals. Independently verify generated
PFX, PEM, identity and root linkage. No private bytes in logs or receipts.
This covers only isolated provider execution. Keep ordinary service admission,
MCP dispatch, other hosts and production adoption gated.
