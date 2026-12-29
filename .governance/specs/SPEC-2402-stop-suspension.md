# Explicit stop retires obsolete suspension

Active Development under #2379 and #2318.

1. After an authorized stop, retain suspension for services required by other
   desired roots. Retire the stopped root and its exclusively released dependencies
   from suspension in the same transaction that retires their desired intent.
   A refused stop leaves the saved intent unchanged. A confirmed fleet stop
   clears suspension for all released services. Mere shutdown is not a fleet command.
2. Reproduce with a real exit, explicitly enabled catalog-bound autostart and
   clean reopen. Confirm unrelated autostart runs only after explicit release.
   A retained desired root with a suspended dependency must remain suspended
   through unrelated stops and reopen. Exercise both single and fleet stops.
