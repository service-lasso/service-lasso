# Native workspace state · #2203

`lasso-state` implements SPEC-2202 R1. It is opt-in, has no default workspace,
and never starts processes, imports PID authority or rewrites TypeScript files.

```rust,no_run
use lasso_state::{Change, Workspace};
let mut workspace = Workspace::open(std::path::Path::new("/absolute/disposable/root"))?;
let snapshot = workspace.snapshot()?;
let generation = workspace.commit(snapshot.generation, vec![
    Change::put("service.example", serde_json::json!({"running": true})),
])?;
assert_eq!(workspace.read("service.example")?, Some(serde_json::json!({"running": true})));
# Ok::<(), lasso_state::Error>(())
```

The sole native owner holds `Workspace` for its lifetime. Its nonblocking OS lease
is released on Drop or process death. Never unlink the lease file to reclaim it.
The supervisor must own the lease and mediate engine writes. This native lease
does not coordinate with the TypeScript lock protocol. R4/R7 must stop and
reconcile the old owner before admitting mutation of a migrated workspace.

Native documents live in one bounded JSON snapshot under
`.service-lasso/native-state/state.json`; named documents are JSON values rather
than filesystem paths. CAS compares the snapshot's monotonically increasing
`u64` generation. Concurrent requests must serialize through the holder; stale
revisions fail. `Change::delete` removes a native key. Restore is an explicit new
commit with a fresh generation, never an automatic rewind of accepted writes.

Commit writes/fsyncs a candidate, writes/fsyncs a before/after journal, atomically
renames the snapshot, publishes an independent accepted-state witness, and
removes the journal. The rename is the commit point. Reopen discards an
unpublished candidate or completes witness/cleanup after publication. It never
restores the prior accepted generation over a published one. Missing/corrupt
heads, mismatched witnesses, unknown versions and ambiguous journals block.
An IO error after publication has an unknown caller outcome: reopen and inspect
the generation before retrying. Do not assume a failed return means no commit.

Linux syncs files and parent directories. Windows flushes file contents and uses
atomic OS replacement; Windows directory metadata flushing is not universally
supported. Native process-kill tests cover each commit phase on both OSes; they
are not a storage-device/power-loss certification. Filesystems must provide OS
file locks and atomic same-directory replacement. Network filesystems and macOS
are not qualified by this work.

Capability-held directories, nofollow component traversal, regular singly-linked
files, owner checks, safe names, identity checks and bounded JSON reject
redirects, special files, replaced roots, duplicate keys and unknown schemas.
Unix also denies group/world-writable selected roots and state artifacts.
Windows requires the current-user owner SID and rejects mutation rights for
other users/groups (SYSTEM is trusted); unknown ACE types fail closed. Newly
created native objects receive an explicit current-user owner and protected
per-user DACL in the original exclusive NtCreateFile call relative to the held
parent. No security-rights reopen or process-token change is required. Existing
roots are never repaired or adopted by this operation. Neither same-user
malicious mutation nor a privileged administrator is a protected trust boundary.

`inspect(&WORKSPACE_POLICIES[i])` reads the five existing ownership, generation,
instance, startup and endpoint formats without modifying their bytes. It validates
bounds, version envelopes, workspace identity and essential payload structure.
Reference readers normalize/drop some malformed nested records; this inspection
returns raw JSON and never grants ownership, endpoint or process authority.
R4 must independently reconcile each actual OS identity before use. Service
`.state` documents stay untouched and are not imported into the native snapshot.
Custom service/runtime roots inside legacy documents remain unchanged.

Proofs: `cargo test --locked --manifest-path rust/state/Cargo.toml`, then after
`npm ci && npm run build`, run
`node rust/state/tests/reference-compatibility.mjs rust/state/target/debug/state-fixture`.
Use `.exe` on Windows. All roots and processes in these proofs are disposable.
The reference comparison uses the actual five TypeScript readers and native
inspection on identical current/legacy documents, checking original bytes.

The owner is `Send` but deliberately `!Sync`: read/recovery methods can clean
interrupted private files. Put it behind a mutex to share it between threads.
`decode_bounded_json` provides a separate duplicate-rejecting decoder for manifest
consumers: 4 MiB input, depth 32, 256 keys/object, 4096 items/array, 4096
characters/key and 1 MiB characters/string. It grants no schema/command authority;
native state keeps its stricter 256 KiB/depth8/array256/string4096 quotas.

`create_private_workspace(absolute_path)` creates the final directory component
exclusively with private current-user ownership/permissions and returns its held
lease. Parent components must already exist and must not redirect. An existing
final directory is an error; use `Workspace::open` only after its strict authority
checks pass. This helper supports ordinary Windows clients and elevated hosted
fixtures without accepting a shared Administrators owner or modifying tokens.


Reader compatibility is unchanged until an explicit fenced commit adopts
minimumReaderVersion:2. It is a closed compatibility requirement, not process
or document authority. Default v1 snapshots omit the field byte-for-byte;
ordinary subsequent commits preserve an adopted requirement. Unknown and
downgrade requests and decreasing journal transitions fail before writes.
Older closed-schema readers reject the fenced head or journal.after before
native recovery can accept or clean it. An unpublished pre-journal candidate
is not adoption; compatible recovery follows the published-head commit point.
Restart2440 retains its separate private epoch, linked journal and all effect
admission checks. Rollback requires an explicitly qualified compatible snapshot,
not clearing the reader field or silently downgrading a live workspace.
