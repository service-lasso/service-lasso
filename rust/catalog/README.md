# Native catalog acquisition · #2204

`lasso-catalog` implements SPEC-2202 R2 as a standalone locked library. It does
not start services, invoke JavaScript, change manifests, adopt a workspace,
acquire anything while browsing, or bundle service archives.

```rust,no_run
use lasso_catalog::{Catalog, Host, Installer, resolve};
use std::path::Path;
# fn example() -> lasso_catalog::Result<()> {
let catalog = Catalog::load(Path::new("services"))?;
let manifest = catalog.entries.iter().find(|m| m["id"] == "echo-service").unwrap();
let selection = resolve(manifest, &Host::current())?;
// Policy must approve this exact selection; browsing is never approval.
let approved = true; // replace with the policy decision in the caller
let installer = Installer::new(Path::new("private-native-cache"))?;
let receipt = installer.acquire(&selection, approved, false)?;
// A trusted process owner may use receipt.command, receipt.args and receipt.root.
let offline = installer.acquire(&selection, approved, true)?;
assert!(offline.reused);
# Ok(()) }
```

Catalog entries retain the full parsed manifest, including catalog metadata,
provider declarations, runtime and setup configuration. Resolution follows the
reference exact process architecture, legacy OS, default order. Unknown targets
never use a different architecture's entry. Explicit manifests must name a
release tag, archive asset, supported archive format and relative command.
Custom release API authorities fail visibly. Manifest `sha256` and
`checksum.value` must agree. API digests and named checksum assets must agree
with stronger manifest pins; disagreement never downgrades to another source.
Only HTTPS is accepted, including up to five redirects, with anonymous bounded
requests. Credentials are never read from the environment. The public GitHub
API must be available on a cold install. Asset metadata binds exact size and
SHA-256 before extraction; missing pins fail closed.

The caller supplies an **owned private cache**, separate from service roots.
Each immutable selection gets a content-addressed installation and exclusive
file lock. ZIP/tar extraction rejects redirected paths, links, devices,
case-insensitive duplicates, Windows aliases, special files and oversized
members/archives. Files are synced before publication; Unix directories are
synced around renames. Windows uses synced file writes and native same-volume
rename; power-loss directory flush is not claimed. A durable receipt records
source selection, archive size/hash and installed file hashes. Every reuse
rechecks identity, files, command and native executable architecture. Scripts
are retained as scripts; this crate does not establish interpreter availability.

A failed new version leaves previous version directories intact. Failed staging
is removed by RAII; next acquisition removes only matching identity staging
left by process death while holding that identity's lock. Interrupted repair
renames restore the prior directory before validation, or revalidate the newly
published directory before removing its old corrupt copy. This is not an active
version pointer, update policy, workspace lease or supervisor launch authority;
#2206 owns integration of those decisions. Caller-owned cache permissions are
required; protection against concurrent malicious cache owners is not claimed.

Proof commands:

```sh
cargo fmt --manifest-path rust/catalog/Cargo.toml -- --check
cargo test --locked --manifest-path rust/catalog/Cargo.toml
cargo test --locked --manifest-path rust/catalog/Cargo.toml --test catalog real_echo -- --ignored --nocapture
```

The explicit real-download test installs the checked-in pinned Echo release,
checks immutable independently recorded SHA-256 pins, runs its native `--help`,
reuses warm/offline, preserves a good version after a failed replacement and
repairs corrupted installed bytes. It uses a disposable cache and removes it.
The ordinary suite proves real catalog metadata, exact-host behavior, approval,
offline denial, malicious members, invalid archives, symlinks, native machine
mismatch, locking, interrupted-staging recovery and receipt/file corruption.
Fault injection is local fixture evidence; real native downloads are separate
Windows/Linux CI steps. No release or live workspace proof is implied.

Dependency review: the initial ZIP 2.6.1 candidate was rejected for
[GHSA-m665-v7pm-7grj](https://github.com/advisories/GHSA-m665-v7pm-7grj),
[GHSA-q7v9-x93c-xqv3](https://github.com/advisories/GHSA-q7v9-x93c-xqv3) and
[GHSA-8hxf-qr8p-62x4](https://github.com/advisories/GHSA-8hxf-qr8p-62x4).
The direct dependency and lock now use ZIP 9.10.1, above the advisory fixes
(9.0.5 / 9.0.0). Extraction explicitly enables full local/central header
consistency. A malformed dual-name fixture is rejected and the existing
unsafe-member, symlink and real native archive controls remain required.
