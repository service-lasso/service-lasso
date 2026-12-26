# Development · #2552 · Native lifecycle hook phases

## H1 · Admission and ownership
Re-use the bounded native Doctor executable and literal input checks for
preRestart, postRestart, preUpgrade, postUpgrade, rollback and onFailure.
Bind service, inventory, phase, ordered declaration and native program
content. Revalidate before every launch. Use the existing task custodian,
explicit environment only, bounded deadlines and private streams. Stop on
uncertain outcomes. Preserve the existing Doctor binding and semantics.

## H2 · Independent comparison
Compare real generated hook runs against the previous evaluator for success,
default block, warning, continue, timeout, effect ordering and drift. Keep
execution confined to disposable tests until durable lifecycle claim and
recovery are integrated. No new remote execution entry point, automatic
adoption, shell evaluation, public streams, production switch or GA claim.
