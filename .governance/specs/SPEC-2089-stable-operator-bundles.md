# SPEC-2089 — Stable operator tool distribution

Status: Active. Owner: Core #2089. Mode: Development.

## Intent and decision

Distribute the reviewed immutable GA clients already pinned by @cli/@tui instead
of historical candidate clients. Keep retained historical and scoped protected
v3 contracts independently readable and unchanged. Retained closed stable-ga
receipts are distribution authority only; they never qualify protected candidates.

## Requirements

- GA-2089-1: Ordinary Core archive/npm provider metadata matches source-owned
  exact immutable non-draft, non-prerelease publication pins: repository, tag,
  full source commit, release ID and complete asset IDs, sizes and SHA-256.
  Pin admission retains Git tag and public release readback evidence; ordinary
  acquisition uses the existing checksum-verified provider lifecycle. Never
  acquire source builds.
- GA-2089-2: Ordinary npm/GitHub operator payloads carry only pinned @cli/@tui
  service.json catalog entries and acquire archives using the existing verified
  provider lifecycle (SPEC-2177 AC-2177-1..5 and SPEC-2178 AC-2178-1..3).
  Protected/scoped and historical payloads retain every platform archive,
  the CLI Node22 portable archive,
  SHA256SUMS.txt and service.json. Verify downloaded and retained byte digests,
  exact checksum inventory, canonical regular contained paths and closed receipt.
  Stable provider tag and local platform archive/digest must match Core services.
- GA-2089-3: Actual clean ordinary Core archive/npm consumers prove acquired native CLI/TUI
  --version, exact TUI full source SHA, connected CLI read,
  safe unreachable error and explicit confirmation denial, and attached TUI
  unavailable/connected/help/quit. Keep native OS coverage and security guards.
- GA-2089-4: Historical mutable receipts remain historical; stable receipts are
  rejected by requireProtected and v3 qualification. No confirmation/auth, token
  custody, candidate qualification or publication policy is weakened.

## Pin update procedure

Publish CLI/TUI through their existing stable workflows first. In one reviewed
Core pin update, refresh service @cli/@tui tags/assets/digests and the immutable
stable publication catalog from the same downloaded releases. Reverify checksum
manifests, service manifests, tag targets, acquired native versions and ordinary
consumer proofs. Historical/protected/scoped bundled and portable proofs remain
separate. Pin mismatch fails staging before download.

## Proof

Targeted stable receipt/adversarial tests, existing historical/protected suites,
ordinary release/npm consumer checks and actual acquired Linux clients;
required CI and native Linux/macOS/Windows terminal lanes remain applicable.
