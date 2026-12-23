# Operator receipt retirement (#2295)

Active SPEC-2202 R5 / #2250 extension. Under the supervisor lease, retire
only validated, expired terminal operator records. Never drop queued,
running or ambiguous work. Stage content-addressed private segments and
commit the segment index, reduced operations ledger and paired lifecycle
receipt removal in a single generation. Unreferenced stages must be inert.
Validate each segment before trusting its keys on reopen. Refuse archived
keys without ever repeating a service effect. Bound volume and keep capacity
refusal before dispatch. Test replay and missing, redirected or corrupted
segments using real disposable workspaces. Include the focused controller in
the full migration checks. No live workspace access or production promotion.
