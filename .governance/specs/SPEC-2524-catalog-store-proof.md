# Development · #2524 · Bind generated store trials

## S1 · Review surface
Under #2285 and #2347 account for all 17 shipped catalog manifests by
normalized file digest and explicit disposition. Validate independent
identities and closed directory membership before and after each trial.
Reject duplicate fields, redirections, incomplete coverage or any drift.
Require stable native migration, supervisor, process and API executables
and catalog helper across both metadata scenarios and the generated stores.

## S2 · Admission
The controller owns execution. Only exact same-run machine-checked
successes count, including startup and each old reader. Reject missing,
duplicate or substituted participants. A generated receipt never waives
unmapped service data, secrets, arbitrary lifecycle or live owner gates.
The binding receipt distinguishes generated identity matching from combined
admission: an outstanding metadata aggregate gap keeps combined admission
false even when the generated trials and their identities match.
Exercise real Linux x64 fixtures and negative tests before integration.
