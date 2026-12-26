# Development · #2493 · Local variable readiness

## V1 · Native decisions

Extend SPEC-2268 A under #2252. For ordered variable probes use only explicit
manifest environment entries and supported derived local keys. Accept bare
and wrapped local names with reference trimming. Missing and blank values
are unhealthy. Preserve ordered attempts, delays, optional behavior and
early-exit checks. Reject malformed selectors, Broker references, unsupported
runtime scopes and unexpected fields before dispatch. Never source an ambient
process variable or include a resolved value in probe evidence.

## V2 · Proof

Compare generated required, optional, wrapped, empty, missing and positive
controls with the previous readiness evaluator and an actual supervised child
on an empty PATH. Verify cleanup and value privacy. Exercise negative parser
cases, strict lint, distinct review, hosted gates and exact postmerge checks.
Existing timing bounds remain. File, UDP, hooks and host parity remain separate.
