# Native operator launch (#2405)

Active Development under #2383 and #2379. Preserve SPEC-2177 metadata-only npm.

1. The Rust service-lasso entrypoint accepts cli and tui with explicit target
   selection or informational arguments. Default services and workspace roots
   follow the current checkout contract and explicit SERVICE_LASSO overrides.
   Until instance discovery is integrated, reject implicit target selection.
   Never fall back to a PATH client. Unknown commands and unsafe targets fail
   before acquisition. Validate direct HTTP(S) origins here and leave named profile validation to the owning client. Do not replace the installed default in this slice.
2. Resolve the exact enabled provider from the selected trusted services root.
   Reject redirection, ambiguous metadata, channel, wrong repo, unpinned version,
   unexpected command or launcher arguments, missing platform and digest.
   Use existing Rust catalog acquisition only on an explicit client request.
   Informational requests use verified offline state only. Do not package an
   archive. For a client cache, retain the pinned archive in the private cache
   and compare its freshly verified payload inventory on reuse. Require native
   host architecture. Prefer the release's Rust terminal companion while the
   catalog transition is in progress. Never treat legacy CLI bytes as Rust proof.
3. Forward literal arguments and exit status with inherited terminal descriptors.
   Keep private supervisor and Broker environment out of client children.
   Exercise real pinned launches, offline reuse, no implicit preparation for
   help, tampered payload and receipt, alternate repo/command and missing pin.
   Also exercise a generated offline installation of actual Rust clients without
   Node or Go. Production release identity remains separately required by #2384.

4. Validate the host-specific native image before invoking either client.
   The catalog declares separate macOS x64 and arm64 assets. Admit thin,
   little-endian 64-bit Mach-O executables matching that exact CPU and
   executable file type. Refuse truncated headers, foreign architectures,
   libraries, universal binaries and scripts. Test both CPU selections and
   negative cases independently of native execution on actual macOS hosts.
