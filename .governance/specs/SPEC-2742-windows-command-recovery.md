# SPEC-2742 — Windows supervised command recovery observation

Development under #2742 and SPEC-2718 I2/I4. The historical Windows readiness
timeout remains unexplained; the same candidate also passed. Do not infer a cause
from the cleanup message.

- W1: An independent generated command observation must bind each Windows gateway and its inherited
  process tree to a test-owned OS job before releasing owner material. After forced
  owner termination, require observed gateway exit and an empty owned job before
  launching recovery. Unknown ownership, failed observation, or a nonempty job at
  the existing bounded cleanup deadline fails closed; no PID adoption or forced
  tree cleanup is permitted.
- Preserve the original unwrapped gateway scenario as an independent required run;
  the job-observed variant must not replace it. Do not set job kill-on-close or
  intentionally terminate the owned tree.
- W2: Distinguish readiness timeout, owner exit before readiness, malformed or
  unexpected event, and process-tree observation failure using fixed non-sensitive
  labels. Do not expose gateway output, paths, credentials or request contents.
- W3: Preserve the original five-effect interrupted-claim, uncertainty, no-replay,
  capacity, cancellation, and shutdown assertions and deadlines. Prove the real
  generated gateway on native Windows; a passing run does not explain the historical
  intermittent failure. Keep the issue open if the underlying cause remains unknown.
