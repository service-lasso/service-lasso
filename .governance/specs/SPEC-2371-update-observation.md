# Active · #2371 · Operator service observations

## U1 · Inventory and detail
Use Core lifecycle state for installed and configured flags. Read the service's own persisted, validated lastCheck status passively for inventory and detail. Missing state means not_checked. Corrupt or inaccessible state means unknown for that service only. Expose no candidate data, source values or diagnostics. Do not perform a remote check or grant a mutation. Preserve the strict failure of the dedicated form on malformed input.

## U2 · Verification
Exercise both real HTTP routes with empty, valid, mismatched and corrupt state. Prove the file is unchanged and no private sentinel crosses the response. Both clients admit the closed vocabulary. Verify coexistence with #2364.
