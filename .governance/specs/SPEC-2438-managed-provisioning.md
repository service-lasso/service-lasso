# Managed Broker provisioning (#2438)

Active under #2379, #2266 and #2252. Depends on #2409, #2410, #2338.

## P1. Trusted enrollment

Use only the generated enrolled supervisor capability. Require verified
catalog executable, subject, private peer PID and workspace binding before
lookup, mutation and launch. Create no public secret transport or generic
write route. Do not adopt existing profiles or production data.

## P2. First run

Before initialization validate the current catalog and all generated
declarations. Match the reference first-run provisioning behavior. For each
declared generated ref, resolve under a service-scoped lease, leave existing
values untouched, and use a separate lease for a missing create-only entry.
Never substitute an unresolved required input. Return the count of resolved
or created declarations only after the producer and operator binding are
confirmed. No value, digest or signing information in reports. Preserve
unconfirmed state after interruption and refuse destructive retries.

## P3. Runtime

Reattach the scoped connector before warm startup, revalidate on effects
and retain service isolation. Keep direct actions and setup scripts outside
the consumer contract. Do not shut down healthy dependencies on failed
preflight. Preserve explicit operator credential acknowledgement and session
revocation, while denying any generic access to Broker material.

## P4. Proof

Use a temporary private root and a genuine verified Broker. Require actual
cold initialization, first login, real consumer start, warm restart and
stable values. Exercise malformed policies, authority drift, denied inputs,
interrupted provisioning and cleanup. No production or release operations.
