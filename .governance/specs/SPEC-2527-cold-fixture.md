# Development · #2527 · Cold acceptance order

## C1 · Setup
For #2379 full controller runs, build state-fixture under the locked state
manifest before the first service or action trial. Require a regular,
executable host-specific artifact. A failed prerequisite must remain red.

## C2 · Regression
Verify call ordering, missing and redirected fixtures, then exercise
selected actions and reload on an empty target in the combined controller.
Do not alter trial assertions, admission or live state.
