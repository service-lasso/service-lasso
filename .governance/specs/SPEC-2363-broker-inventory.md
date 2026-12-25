# Active · #2363 · Installed Broker inventory identifiers

## BI1 · Compatible closed metadata
Operator v2 inventory accepts installed Broker source identifiers: bare identifiers and a single colon separating two safe nonempty identifier segments (including generated, broker-generated and management producers). Preserve the existing 128-byte limit and reject whitespace, control characters, paths, URLs, empty segments and extra separators. Preserve the closed six-field row, state allowlist, reference validation, duplicates refusal and consumer reconciliation. Never resolve or expose values or provider errors.

## BI2 · Client compatibility
Keep provider a string in the existing row schema. A valid installed identifier must survive the real Core HTTP projection and remain readable by the Rust client without changing authentication or public row fields.

## BI3 · Proof and limits
Exercise installed identifier shapes and malformed identifiers, pagination, authenticated management transport and unavailable-source privacy. Apply the candidate projection to the authorized installed provider through a private read-only context; emit only outcome/counts. Do not alter live user runtime or claim release qualification.
