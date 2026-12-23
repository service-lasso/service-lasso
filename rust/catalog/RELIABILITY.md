# Catalog transport evidence (#2312)

Transport errors expose only fixed categories, optional numeric HTTP status and
attempt count. Core preserves these safe categories instead of replacing them
with its generic admission/verification refusal. It still hides all other catalog
errors behind that generic refusal. No credentials, URL, response body or private
host path enters the transport error or its Debug representation.

The client preserves HTTPS-only requests and the existing redirect cap. It disables
reqwest's implicit retry policy so its own three fetch attempts are authoritative.
Each fetch keeps one 120-second budget across attempts, delays and body reads.
Connection/timeouts, interrupted bodies and HTTP 408/500/502/503/504 can retry with
one/two-second backoff. HTTP 403 with rate-limit headers and HTTP 429 are separately
reported. A primary reset boundary takes precedence over a shorter Retry-After;
unknown, malformed or >10-second waits stop with safe actionable refusal. No token,
alternate API, direct-asset fallback or cache seeding is added.

All release/tag/asset/URL/digest/checksum/host/archive validation remains in the
installer. Verification refusals are never converted to transport retries. Offline
acquisition still returns only a verified installed receipt and performs no fetch.
The source fake-response test constructor is private under cfg(test), permits only
its own loopback trials, and cannot configure the production Installer.

Local Linux proof commands (CARGO_INCREMENTAL=0, isolated generated caches):

- `cargo test --locked --manifest-path rust/catalog/Cargo.toml` covers real local
  HTTP recovery/exhaustion, rate/refusal policy, oversize/truncated streams, bounded
  stream deadline, private-error projection and existing archive/cache guards.
- `cargo clippy --locked --manifest-path rust/catalog/Cargo.toml --all-targets -- -D warnings`
- `cargo clippy --locked --manifest-path rust/core/Cargo.toml --all-targets -- -D warnings`
- The unchanged explicit `real_echo` test passes cold, warm, offline and corruption
  repair with pinned Linux SHA-256 f113b0fcfcd6d8474906c4ca2e7b57eae9563f0f1353b6c6a9fee6a348b29445.
- The unchanged Core `released_echo` test passes actual unseeded install, configure,
  launch, real health, restart/stop, online/offline update and retained service data.
  Both tests use fresh temporary workspaces.

The unchanged baseline cold test also passed locally. Hosted Echo failure logs
158221507673 and 158221966560 lost the underlying category; their specific cause
is unconfirmed. This change makes future failure actionable and can recover brief
transient faults; it cannot promise success during rate limiting or upstream outage.
Hosted Linux and Windows gates remain necessary; local source checks do not qualify
Windows or authorize a release, deployment, live migration or adoption.
