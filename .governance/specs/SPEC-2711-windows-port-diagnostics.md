# SPEC-2711: Gateway preferred-port bind diagnostics

Status: active Development. Issue: #2711. This supplements SPEC-2383's startup port policy.

A fixed port must fail on any bind error. Preferred selection tries its requested port and, only for address-in-use, searches the existing unconfigured allocator order (higher ports through 65535, then 4000 up to the requested port). Each failed candidate may be skipped only for address-in-use. Other errors, including ambiguous Windows WSAEACCES (10013), fail closed with the original typed cause and the failed candidate and selection stage. Automatic port zero remains a kernel-selected listener; non-conflict errors fail closed. Successful selection returns the actual held listener without a probe/reopen gap.

Prove ordering and failure behavior with deterministic injected bind results, including occupied and ambiguous or unrelated errors at both stages. Retain the real occupied-port regression and verify actual listener custody. Execute Linux and native Windows tests. The historical Windows failure did not report the candidate and does not establish its cause; a retry is not causal proof. Resolving host-excluded candidates or distinguishing an exclusive conflict from other WSAEACCES causes requires further authoritative evidence and is not claimed by this change. No host settings are modified.
