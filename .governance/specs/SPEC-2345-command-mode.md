# POSIX native catalog command mode (#2345)

Active under SPEC-2202 R2 and #1363. After validating architecture on
fresh acquisition and after full receipt verification on reuse, ensure
the declared regular command is executable by the owner. Never follow
links, accept shared inodes, broaden other permissions or modify adjacent
members. Reject unsafe modes. Test real Linux OpenObserve and offline
reuse, failure paths, neighboring files and unchanged non-Unix behavior.

Generated verified-command fixtures, including provider aliases, must explicitly
set private owner-executable permissions before writing receipts; host build
umask and copied build-output permissions grant no catalog admission authority.
