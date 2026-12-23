# Local patched http-cache-semantics

Vendored from locked npm http-cache-semantics 4.3.0; original SHA-256 hashes are in UPSTREAM.json. The local 4.3.0+service-lasso.1 version is not an upstream release. Upstream license is retained. Used only as a contributor/docs dependency replacement.

The local changes retain zero-TTL revalidation and linear comma tokenization for Vary and Connection fields. Wildcard matching and own-header comparisons come from upstream 4.3.0.
