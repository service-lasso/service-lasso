# MCP claim test settlement

Active #2486 under #2379 and #2382. The reference test for #1465 must
observe one operation for the two matching submissions and a conflict for
the changed fingerprint. Release the held operation, await successful
terminal persistence through its real owner and verify no further owned
work before removing the private fixture. Exercise completion later than
the old 50 ms cleanup delay. No skipped claim checks, product changes or
generic removal retries.
