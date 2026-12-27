# Development · #2494 · File readiness

## F1 · Local existence

Extend SPEC-2268 A under #2252. Admit portable slash-delimited paths under
the owned run root only. Allow a leading ./ and explicit service-root or
data-path selectors. Refuse absolute host input, escapes, empty segments,
unsupported expansion and unexpected options. Re-probe at every attempt
and status read, with the existing timing limits. Traverse from the disk
anchor by no-follow directory handles and inspect only final metadata.
Directories, redirected entries, multiple links and missing files are not
healthy. Do not emit paths, read file contents or modify the probed file.

## F2 · Evidence

Compare reference and real supervised readiness against disposable generated
files, missing and optional cases. Exercise delayed creation, disappearance,
invalid selectors and redirected parents/leaves. Run strict lint, distinct
review, normal hosted gates and exact postmerge verification. No authority
over host files, publication or adoption.
