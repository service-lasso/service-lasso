# SPEC-2312 — Native catalog transport reliability

Active Development; #2312 under #2253 / #2202, SPEC-2202 R2 / R5–R7.

## Observed defect

Hosted Linux cold Echo acquisition failed twice at install with the Core wrapper
`catalog admission or verification failed` (jobs 158221507673 / 158221966560).
The wrapper loses the transport category. A previous CLI public cold request
observed GitHub API 403/rate limiting. These observations do not establish that
both Echo failures share that cause. Preserve their failed evidence and the
existing real cold acquisition tests; do not seed them to obtain a pass.

## Requirements

- CAT-1: Classify transport failures using closed safe categories. Distinguish
  rate limiting, transient upstream/network unavailability, terminal HTTP refusal,
  transport policy refusal and oversized download. Expose only stable category
  and optional numeric HTTP status; never raw request URLs, body, credentials,
  host paths or upstream error strings. Preserve generic verification refusal for
  nontransport admission failures until separately reviewed.
- CAT-2: Retry only identical idempotent GET requests for bounded transient
  conditions. At most three fetch attempts (each retains the existing redirect
  cap) and one 120-second per-fetch wall budget,
  including delays and streaming. Use bounded backoff; obey a supported short
  Retry-After delay, stop immediately for a longer/unsupported server delay.
  Never retry authorization/identity/digest/archive/path/host refusals as success,
  bypass TLS/redirect checks or fall back to a different source/asset.
- CAT-3: Preserve explicit approval, exact host, selected repo/tag/asset identity,
  all manifest/API/checksum digest comparisons, HTTPS-only request policy and
  redirect bounds. No credentials, secret enrollment or release fallback changes.
  Offline must perform no network I/O and must retain verified cache semantics.
- PROOF-1: Automated local transport trials exercise transient recovery, bounded
  exhaustion, rate-limit handling, terminal refusal, size/stream failures and safe
  errors without exposing private fixture URL/body values. Retain existing archive,
  identity, cache corruption and offline tests. Execute actual unseeded public Echo
  cold/warm/offline/repair acquisition and real Core cold install on Linux; focused
  hosted CI must execute native Windows too. Report genuine upstream refusal as
  failure, with actionable safe evidence and no fake qualification.

## Delivery boundary

Own rust/catalog lib/transport/tests and minimal Core catalog error mapping.
Preserve other workers' process/action changes. Distinct review and actual gates
precede normal develop merge; verify the merged exact tree. No live state,
publication, deployment, release or semantic adoption is authorized.

Rate-limit handling follows [GitHub response-header guidance](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#exceeding-the-rate-limit); long or unknown waits remain explicit refusal rather than early retries.

## Windows offline fixture budget correction

The actual Windows gate consumed its one-second fixture-wide budget during the
first refused loopback connection, correctly reporting one bounded attempt.
Use a ten-second fixture budget to prove all three logical refusals on both
hosts, retaining exact attempt/category/privacy assertions and adding an explicit
eleven-second observed wall bound. Production budgets and retry rules are unchanged.
