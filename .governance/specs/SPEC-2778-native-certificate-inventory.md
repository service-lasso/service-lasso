# SPEC-2778 — Native operator certificate inventory

Active Development; issue #2778; extends SPEC-2366 CV1.

- NC1: Native gateway serves authenticated workspace readers GET /api/operator/v2/certificates with no parameters using the established v2 envelope; deny anonymous and non-reader roles and reject parameters.
- NC2: Read only fixed public @localcert data/mkcert.pem and data/rootCA.pem when the provider is discovered. Bound and safely admit regular files, reject links and malformed/unavailable inputs, and project only kind, status, days, and algorithm. If provider absent, return empty rows.
- NC3: Exercise both valid and unavailable inputs, provider absence, authentication and parameter handling, and preserve v1 trust behavior. Local fixture tests do not prove full-stack release readiness.
- NC4: Reconcile the existing #2622 C1–C4 implementation in PR #2625 as the single owner of this route. The supervisor selects the active native generation, or the verified catalog provider before materialization; an unsuccessful native read never falls back to catalog data. Preserve the existing public response and #2778 HTTP and v1 controls. Exercise ordinary generation and restart with lifetimes distinct from the catalog, for both admitted reader roles. Preserve #2625 attribution and do not alter its branch.
