# SPEC-2814: Hard-crash fixture exit attribution

## H1 — Closed child-exit observation

The protected Windows recovered generation-committed fixture failed before injection in jobs 164425863528 and 164461931649. Their `crash_exit` stage does not distinguish timeout, an unexpected exit, a signal or an observer failure. Record a fixed, bounded exit observation in the existing fixture custody report for formal and recovered rows: expected exit, other exit, signal, timeout, observer failure, or unavailable. Do not include raw codes, signal names, errors, paths, process identities, output or secrets. The default before observation is unavailable; unknown/malformed outcomes fail closed. The observation must not change the 120-second deadline, existing 86/null assertions, thrown error, cleanup, fixture retention or process custody.

Exercise real expected exit and timeout, closed classifications for unexpected exit, signal and malformed outcomes, and preservation of observer errors and existing cleanup. Obtain distinct review and native checks. Prior failures remain separate; this observation is not a diagnosis, product fix, release qualification or permission for retries that obscure failures.
