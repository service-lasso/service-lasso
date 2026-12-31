# Development · #2629 · Dashboard HTTP health history

## H1 · Bounded samples
For #2248, #2268 and #2379 keep a per-owned-launch recorder for the first
effective HTTP check in manifest order. Use actual outcome, completion UTC
and rounded monotonic duration. At most 60 samples in the inclusive last
900 seconds, sorted by observation time. Never expose URLs, service
configuration, errors or credentials. No samples from unperformed checks.
Drop the recorder with its launch, including on replacement or restart.
Keep the existing required-check, timeout and process ownership rules.
Do not add probe traffic or synthetic observations.

## H2 · API
GET /api/operator/v2/health-check-samples accepts only 1–25 unique known
serviceId values. Preserve order and authorization as a workspace read.
Response contains observedAt, windowSeconds and typed configured or
not_configured rows in the v2 envelope. Disabled or missing checks do not
yield samples. Reading history never starts or probes a service.

## H3 · Evidence
Prove retention, expiry, clock movement, declaration precedence, selection,
denial, measured success and wrong status, unowned listener refusal, reset
and real Rust TUI client consumption. Use disposable generated workspaces
and actual reference and native owners. No production, adoption or release.
