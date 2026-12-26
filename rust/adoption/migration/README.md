# Production-format migration rehearsal

Development #2247, SPEC-2202 R1/R4/R7. This unattended Linux and Windows controller generates
all fixtures, starts/stops the real reference owner, and invokes Rust for every
import, native edit and restore. No source workspace argument, account,
credential, installed service or manual fixture setup is needed.

```sh
npm ci
npm run build
export CARGO_TARGET_DIR=/absolute/path/to/build-output
cargo build --locked --manifest-path rust/process/Cargo.toml --bins
cargo build --locked --manifest-path rust/api/Cargo.toml --bins
cargo build --locked --manifest-path rust/adoption/migration/Cargo.toml
node rust/adoption/migration/run.mjs "$CARGO_TARGET_DIR/debug"
```

The controller creates private temporary roots and redirects both host registries
before importing the reference. It clears inherited SERVICE_LASSO_/LASSO_
settings and credentials and uses a temporary home and XDG directories. The actual server produces nonempty ownership and
generation records, instance state, startup transaction and endpoint allocation.
Five actual reference readers check them. Rust validates their schema and workspace
identity through lasso-state, stores original bytes with SHA-256 in a journaled
backup document, and imports production `.state/meta.json`. The supported editable
schema is exactly `favorite:boolean` and `dependencyGraphPosition:null|{x,y}`, with
integer coordinates between -100000 and 100000. Original lifecycle envelopes are
archived unchanged; their process identities never grant termination authority.

The controller holds the real legacy lifecycle and metadata locks throughout the
trial. Native processes hold the OS workspace lease. An independently spawned
reference metadata lock contender and native contenders are refused. This is a
trusted same-user disposable test harness: the marker and directory naming are
accident guards, not authorization to migrate arbitrary user data. The Rust
executable is a development companion for this controller, with no default roots.

The rehearsal kills real Rust processes at all five native commit phases and
before, during staging and after restored metadata publication. Reopen is
idempotent. Stale native generations, malformed/duplicate/future/unknown schemas,
foreign workspace identities, redirects and conflicting legacy edits are refused.
Restoration publishes the latest accepted supported metadata, preserves the
verified backup and does not restore stale original bytes over accepted edits.
The real previous-owner strict reader sees native edits; a stale reference CAS
fails and a fresh CAS succeeds. Restore invalidates reference revisions through
the changed metadata bytes, retaining the reference nonce file.

After successful supported restoration and old-owner CAS, the controller starts
a second independent generated-root trial. Its actual gateway, API and custodian
start/stop a real child from that imported native workspace with an empty PATH. These runtime writes are currently
outside the admitted reverse translator. A further rollback must refuse them,
retain the entire accepted native snapshot, and leave restored metadata intact.
No old-owner mutations follow this refusal.
The report includes `supportedSchemas`, `remainingCases`, host and binary hashes.
The same controller runs in `rust-migration.yml`; a failure preserves its generated
root and prints its path. Successful roots are removed by their owner.

This bounded format does not qualify arbitrary service databases, credential
stores, operator ledgers, all native lifecycle state translation,
or native API metadata mutation parity. Those gaps remain in #2202/#2209 acceptance.
It does not authorize live cutover, publication, deployment or release promotion.

### Metadata API trial (#2297)

The refusal-only subprocess now verifies GET /api/services/meta and
PATCH /api/services/migration-demo/meta over real loopback HTTP. The
native supervisor binds the imported single-service fixture to its
generated catalog. It records only authenticated attribution, changed
field names and a scoped replay digest. The harness reopens the gateway,
replays the original request and reads the newest edit with the previous
TypeScript reader from an isolated exported copy. The separate general
rollback check must still reject unmapped native lifecycle writes.
This only proves the declared metadata format. Numeric coordinates
outside the bounded integer migration schema cannot be exported. The
runtime API accepts finite coordinates. Ledger capacity is 128 keyed
mutations before explicit reconciliation. No live state is read.

On Windows use a local drive and pass the absolute debug directory to Node.
The driver uses Windows PowerShell to restrict each new temporary root to
the current account and verify the protected ACL before writing fixtures.
It exercises a junction and a hard link without requiring symlink privileges.
The two hosted jobs run independently. Only a successful native job supplies
execution evidence for that host. Cross-compilation checks compilation alone.

### Startup preference handover (#2287, requires native orchestration #2259)

Run `node rust/adoption/migration/startup.mjs "$CARGO_TARGET_DIR/debug"`
after the same build. The rehearsal uses the actual Linux private settings
envelope written by the previous runtime. An initial clean supervisor stop
establishes a fresh destination without importing a PID. Explicit approval
is bound to the exact input, generated root and catalog. It is a test
confirmation, never a substitute for live operator approval. Verify a real
autostarted process, disable through a native generation-checked write,
reopen, and resume an interrupted export to a separate reader directory.
Only this preference is translated. No live handover or general rollback.

### Echo database rehearsal (#2285)

Run `python3 -B rust/adoption/migration/echo.py "$CARGO_TARGET_DIR/debug"`
after the builds above. The controller downloads and verifies the pinned
Linux Echo release using the native installer. It creates its own ports,
private workspace and operator identity. No external database is needed.
The same catalog release writes the source, runs under native custody and
reads back the returned store in an independent directory. Rust holds the
workspace lease and an exclusive SQLite transaction, accepts only bounded
Echo event snapshots with DELETE journaling, verifies integrity and original
row preservation, and refuses divergent destinations. The original and
backup must remain byte-identical. The previous reader is the service
binary. This does not prove an entire previous Core version can be restored.

The report inventories catalog data path declarations. Only the
echo-service events database is covered. Echo JSON files, echo-tui launch,
OpenObserve, trust material and Broker stores require separate evidence.

### OpenObserve local disk (#2343)

On Linux x64 the migration workflow builds the catalog example
`migration_store` and runs `openobserve.py` with the absolute debug
directory. The controller creates fresh private roots, fetches the exact
release, verifies offline reuse and runs three sequential owners. The
stopped copy includes metadata, SQLite sidecars and the service WAL.
A lease excludes active controlled writers. The driver verifies original
and new records through the released HTTP reader before and after return.
The file inventory is bounded to 512 MiB, 2048 entries and 16 levels.
Any interrupted copy stays private for inspection. This exercise covers
generated single-owner storage only. Live custody, remote storage and
other versions remain unqualified.

### Generated local certificate continuity (#2344)

On Linux x64 the controller obtains the pinned provider setup tool
through the catalog and generates a private temporary CA, keypair and
client PFX. It never runs the install step. The Python test reader uses
the same cryptography dependency as update acceptance to check key
correspondence and issuer signatures. Rust copies the five files through
private staging and verifies bytes, ownership, links and modes. A changed
authority blocks rollback. The old provider then issues new leaves using
the returned authority. These generated fixtures do not enroll a machine
or migrate any user trust store.
For #2339 on Linux, build the Core, process and migration binaries in a common
target directory. Run `python3 -B rust/adoption/migration/echo_terminal.py "$CARGO_TARGET_DIR/debug"`.
It uses a disposable private terminal and the pinned catalog executable. Only
the stopped SQLite event store crosses the boundary. The original observation
file remains retired. Rollback requires the previous executable to read the
appended history from a separate returned copy.

### Stopped action history (#2548, #2573)

The generated refusal-only trial starts and stops a service, reopens the
gateway, then starts, restarts and stops the service again. The native
helper verifies the workspace lease, generation, catalog, stopped accounting
and complete audit chain before writing a separate runtime file. The
previous reader and parser must recover all five actions with no live
PID or generation adoption. This partial file does not claim to reconstruct
runtime timestamps, logs, data or installation settings. Reusing a destination,
even with identical bytes, is refused. A failed write stays in the disposable
trial. Full restoration must still refuse all unmapped native writes.
