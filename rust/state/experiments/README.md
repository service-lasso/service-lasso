# Generated Windows image feasibility

`windows_private_image.rs` is the original, unchanged positive feasibility control for creating a process while the fresh image's writable handle is held. It is retained outside the acceptance test directory because it demonstrated that this proposed handoff is not viable: PR #2772 run 52911688357, Windows x64 job 163810410604 and ARM64 job 163810410240 both failed at process creation with Windows error 32. These failures are evidence, not a passing launch result.

A different execution handoff must independently prove a genuine positive native launch, object identity and write exclusion on both required Windows architectures before any production use. This archived control does not satisfy that requirement. It may be copied into an isolated generated test crate for investigation; never substitute an expected-failure assertion for the required positive proof.
