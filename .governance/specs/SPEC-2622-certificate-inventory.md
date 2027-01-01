# Development · #2622 · Rust Infrastructure certificate inventory

## C1 · Read contract
Under #2379, #2248 and #2366 mirror GET /api/operator/v2/certificates.
Admit existing workspace readers through policy and independent supervisor
checks. No query parameters. Without @localcert return no rows. With the
provider return leaf then authority, each with only kind, status, days and
algorithm. Use existing validity rules including pending, expired, ceiling
days and the inclusive thirty-day threshold. No trust decisions or writes.

## C2 · Ownership
Only the supervisor selects the active service data generation and, before
native materialization, the verified catalog provider directory. Use only
data/mkcert.pem and data/rootCA.pem. No other filenames, keys, external
lookup, caller paths, writes or implicit fallback after a failed native
read. Hold directories and single-link regular files, bound reads at 32 KiB
and recheck identity and bytes. Unavailable or malformed data fails closed
per row. Parse with an established X.509 library. Never return certificate
material, identity strings, raw paths or parse errors.

## C3 · Proof
Use temporary generated roots and actual reference and Rust HTTP owners.
Exercise role denial, missing data, real leaf and authority, malformed and
oversized files, aliases, replacements, clock boundaries and an actual TUI
client. Track installed native generation separately under #2571 and #2379.
This changes no publication, default or host trust.

## C4 · Native creation under a permissive umask
On Unix, create the new @localcert generation directory with mode 0700
before materialization. Keep existing directories unchanged. Do not relax
ownership checks to read a group-writable generation. Check setup and
restart under umask 0002 in the integrated #2379 fixture.

## C5 · Generated Windows certificate fixture
Keep the Windows failures at 8a94147f: the generated real-HTTP test received
an unavailable leaf where it expected a readable certificate. Its ambient
fixture permissions are a possible cause, not established by that assertion.
A test-only correction may create the generated provider beneath an existing
private generated parent, and must verify the unchanged owner-validated
certificate reader can read the leaf before the HTTP assertions. Preserve both
roles, unavailable authority, response shape and all native checks. Report a
fixed reader error category without certificate contents or paths; no production
permission, validation, fallback or response behavior changes. Actual Windows
fixture acceptance and the earlier failure remain separate observations.

The first private-services-root fixture trial introduced a native writable
catalog marker and was refused by catalog admission on Linux; retain that
fixture failure separately. A private parent alone also did not establish
Windows child security in the separate generated-marker study. A revised
test-only fixture may use an exclusively generated private anchor outside the
services tree and its verified held descriptor to create fresh services,
provider, data and certificate inputs explicitly. It must not create native
workspace markers in the services tree, change existing ACLs or weaken the
unchanged certificate reader. Exact Windows directory/file creation, held and
named identity, existing-object refusal and reader acceptance require distinct
review and host proof before claiming the HTTP regression fixed.
